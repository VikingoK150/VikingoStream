use crate::{
    crypto::{derive_session_keys, relay_unwrap, relay_wrap, CipherState, E2eKeypair},
    reliable::Reliable,
    rendezvous::Message,
    ControlMsg, UdpHeader, UdpKind, UDP_HEADER_LEN,
};
use std::{
    io,
    net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};
fn error(msg: &str) -> io::Error {
    io::Error::other(msg)
}
#[derive(Clone)]
pub struct Config {
    pub vps: SocketAddr,
    pub host_id: String,
    pub secret: String,
    pub transport: String,
}
impl Config {
    pub fn from_args() -> io::Result<Option<Self>> {
        Self::parse(&std::env::args().skip(1).collect::<Vec<_>>())
    }
    pub fn parse(args: &[String]) -> io::Result<Option<Self>> {
        let get = |key: &str| args.windows(2).find(|p| p[0] == key).map(|p| p[1].as_str());
        let Some(vps) = get("--vps") else {
            return Ok(None);
        };
        let id = get("--host-id")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| error("Introduce el ID del Host para usar VPS."))?;
        let vps = crate::profile::normalize_vps_addr(vps).map_err(|message| error(&message))?;
        let vps = vps
            .to_socket_addrs()
            .map_err(|_| error("No se pudo resolver la dirección VPS."))?
            .find(SocketAddr::is_ipv4)
            .ok_or_else(|| error("El VPS no tiene una dirección IPv4 disponible."))?;
        let transport = if args.iter().any(|arg| arg == "--force-relay") {
            "relay"
        } else {
            get("--transport").unwrap_or("auto")
        };
        if !matches!(transport, "auto" | "lan" | "p2p" | "relay") {
            return Err(error("invalid --transport"));
        }
        Ok(Some(Self {
            vps,
            host_id: id.into(),
            secret: get("--vps-secret").unwrap_or("").into(),
            transport: transport.into(),
        }))
    }
}
fn socket() -> io::Result<UdpSocket> {
    let s = UdpSocket::bind("0.0.0.0:0")?;
    let r = socket2::SockRef::from(&s);
    r.set_recv_buffer_size(4 * 1024 * 1024)?;
    r.set_send_buffer_size(4 * 1024 * 1024)?;
    Ok(s)
}
fn lan_addrs(s: &UdpSocket, vps: SocketAddr, ips: &[std::net::Ipv4Addr]) -> Vec<SocketAddr> {
    let port = s.local_addr().unwrap().port();
    let mut out = Vec::new();
    if vps.ip().is_loopback() {
        out.push(SocketAddr::from(([127, 0, 0, 1], port)));
    }
    for ip in ips {
        if !ip.is_unspecified() {
            out.push(SocketAddr::from((*ip, port)))
        }
    }
    if let Ok(route) = UdpSocket::bind("0.0.0.0:0") {
        if route.connect(vps).is_ok() {
            if let Ok(addr) = route.local_addr() {
                out.push(SocketAddr::new(addr.ip(), port));
            }
        }
    }
    out.sort();
    out.dedup();
    out.truncate(16);
    out
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Route {
    addr: SocketAddr,
    relay: Option<u64>,
    mode: u8,
}
impl Route {
    fn send(&self, s: &UdpSocket, p: &[u8]) -> io::Result<usize> {
        match self.relay {
            Some(t) => s.send_to(&relay_wrap(t, p), self.addr),
            None => s.send_to(p, self.addr),
        }
    }
    fn accepts(&self, src: SocketAddr, relay: Option<u64>) -> bool {
        self.addr == src && self.relay == relay
    }
    fn label(self) -> &'static str {
        match self.mode {
            1 => "LAN",
            2 => "P2P",
            _ => "RELAY",
        }
    }
}
fn unwrap<'a>(
    packet: &'a [u8],
    src: SocketAddr,
    vps: SocketAddr,
) -> Option<(Option<u64>, &'a [u8])> {
    if let Some((token, p)) = relay_unwrap(packet) {
        if src == vps {
            return Some((Some(token), p));
        }
        return None;
    }
    Some((None, packet))
}
fn probe(flags: u8) -> Vec<u8> {
    let mut p = vec![0; UDP_HEADER_LEN];
    UdpHeader {
        kind: UdpKind::SessionProbe,
        flags,
        chunk_idx: 0,
        chunk_count: 1,
        seq_or_frame: 0,
        timestamp_us: 0,
    }
    .encode(&mut p)
    .unwrap();
    p
}
fn hello(key: &E2eKeypair, mode: u8) -> Vec<u8> {
    let mut p = b"VKH1".to_vec();
    p.extend([1, mode]);
    p.extend(key.public);
    p.extend(key.nonce);
    p.extend(b"vikingo-client");
    p
}
fn response(key: &E2eKeypair, cipher: &mut CipherState, mode: u8) -> io::Result<Vec<u8>> {
    let mut p = b"VKH1".to_vec();
    p.extend([2, mode]);
    p.extend(key.public);
    p.extend(key.nonce);
    p.extend(cipher.seal(&probe(1))?);
    Ok(p)
}
fn parse_key(p: &[u8], kind: u8) -> Option<(u8, [u8; 32], [u8; 16])> {
    if p.len() < 54 || !p.starts_with(b"VKH1") || p[4] != kind || !(1..=3).contains(&p[5]) {
        return None;
    }
    Some((p[5], p[6..38].try_into().ok()?, p[38..54].try_into().ok()?))
}
fn send_encrypted(
    s: &UdpSocket,
    route: Route,
    cipher: &mut CipherState,
    p: &[u8],
) -> io::Result<()> {
    route.send(s, &cipher.seal(p)?)?;
    Ok(())
}
fn recv_match(
    s: &UdpSocket,
    config: &Config,
    lan: Vec<SocketAddr>,
) -> io::Result<(u64, SocketAddr, Vec<SocketAddr>)> {
    s.set_read_timeout(Some(Duration::from_millis(100)))?;
    let request = Message::ConnectReq {
        host_id: config.host_id.clone(),
        vps_secret: config.secret.clone(),
        lan_addrs: lan,
    }
    .encode()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut buffer = [0; 2048];
    let mut last = Instant::now() - Duration::from_secs(1);
    while Instant::now() < deadline {
        if last.elapsed() >= Duration::from_millis(500) {
            s.send_to(&request, config.vps)?;
            last = Instant::now()
        }
        if let Ok((n, src)) = s.recv_from(&mut buffer) {
            if src != config.vps {
                continue;
            }
            match Message::decode(&buffer[..n]) {
                Ok(Message::MatchReady {
                    relay_token,
                    peer_public_addr,
                    peer_lan_addrs,
                }) => return Ok((relay_token, peer_public_addr, peer_lan_addrs)),
                Ok(Message::ConnectErr { reason }) => return Err(error(&reason)),
                _ => {}
            }
        }
    }
    Err(error(
        "El VPS no responde. Revisa el puerto UDP 38810 del VPS.",
    ))
}
fn client_handshake(
    s: &UdpSocket,
    config: &Config,
    token: &str,
    matched: (u64, SocketAddr, Vec<SocketAddr>),
) -> io::Result<(Route, CipherState)> {
    let (relay, public, lan) = matched;
    let mut buffer = [0; 2048];
    s.set_read_timeout(Some(Duration::from_millis(10)))?;
    let mut verification_failed = false;
    for (mode, addrs, limit) in [
        (1, lan, 300),
        (2, vec![public], 1200),
        (3, vec![config.vps], 3000),
    ] {
        if config.transport != "auto"
            && config.transport
                != match mode {
                    1 => "lan",
                    2 => "p2p",
                    _ => "relay",
                }
        {
            continue;
        }
        let key = E2eKeypair::new();
        let req = hello(&key, mode);
        let deadline = Instant::now() + Duration::from_millis(limit);
        let mut last = Instant::now() - Duration::from_secs(1);
        let mut selected: Option<(Route, CipherState)> = None;
        while Instant::now() < deadline {
            if last.elapsed() >= Duration::from_millis(45) {
                if let Some((route, cipher)) = selected.as_mut() {
                    send_encrypted(s, *route, cipher, &probe(2))?
                } else {
                    for &addr in &addrs {
                        let _ = Route {
                            addr,
                            relay: if mode == 3 { Some(relay) } else { None },
                            mode,
                        }
                        .send(s, &req);
                    }
                }
                last = Instant::now();
            }
            let Ok((n, src)) = s.recv_from(&mut buffer) else {
                continue;
            };
            let Some((wrapped, p)) = unwrap(&buffer[..n], src, config.vps) else {
                continue;
            };
            if wrapped != if mode == 3 { Some(relay) } else { None } {
                continue;
            }
            if let Some((route, cipher)) = selected.as_mut() {
                if route.accepts(src, wrapped) {
                    if let Ok(plain) = cipher.open(p) {
                        if UdpHeader::decode(&plain)
                            .is_ok_and(|h| h.kind == UdpKind::SessionProbe && h.flags == 3)
                        {
                            return Ok(selected.take().unwrap());
                        }
                    }
                }
            } else if let Some((remote_mode, public, nonce)) = parse_key(p, 2) {
                if remote_mode != mode {
                    continue;
                }
                let Ok(mut cipher) =
                    derive_session_keys(&key.secret, public, token, nonce, key.nonce, false)
                else {
                    continue;
                };
                if cipher.open(&p[54..]).is_ok_and(|plain| plain == probe(1)) {
                    let route = Route {
                        addr: src,
                        relay: wrapped,
                        mode,
                    };
                    send_encrypted(s, route, &mut cipher, &probe(2))?;
                    selected = Some((route, cipher));
                    last = Instant::now();
                } else {
                    verification_failed = true;
                }
            }
        }
    }
    Err(error(if verification_failed {
        "Token E2E no coincide. Comprueba la clave del host y cliente."
    } else {
        "Host no responde al handshake E2E; comprueba conectividad y relay."
    }))
}
pub struct Bridge {
    pub address: SocketAddr,
    pub transport: &'static str,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
pub fn connect(config: &Config, token: &str, ips: &[std::net::Ipv4Addr]) -> io::Result<Bridge> {
    let wire = socket()?;
    let matched = recv_match(&wire, config, lan_addrs(&wire, config.vps, ips))?;
    let (route, cipher) = client_handshake(&wire, config, token, matched)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    let udp = UdpSocket::bind("127.0.0.1:0")?;
    let udp_port = udp.local_addr()?.port();
    let sock = socket2::SockRef::from(&udp);
    sock.set_recv_buffer_size(4 * 1024 * 1024)?;
    sock.set_send_buffer_size(4 * 1024 * 1024)?;
    listener.set_nonblocking(true)?;
    let stop = Arc::new(AtomicBool::new(false));
    let done = stop.clone();
    let vps = config.vps;
    let worker = thread::spawn(move || {
        let until = Instant::now() + Duration::from_secs(3);
        let stream = loop {
            if done.load(Ordering::Acquire) || Instant::now() > until {
                return;
            }
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(1))
                }
                Err(_) => return,
            }
        };
        if let Err(e) = bridge_loop(
            &wire,
            route,
            cipher,
            stream,
            udp,
            None,
            Some(udp_port),
            vps,
            &done,
            None,
            None,
        ) {
            eprintln!("[client-vps] {e}")
        }
    });
    println!("[client-vps] transport={} e2e=true", route.label());
    Ok(Bridge {
        address,
        transport: route.label(),
        stop,
        worker: Some(worker),
    })
}
pub fn start_host(
    config: Config,
    token: String,
    backend: SocketAddr,
    ips: Vec<std::net::Ipv4Addr>,
) -> io::Result<()> {
    let wire = socket()?;
    let addresses = lan_addrs(&wire, config.vps, &ips);
    let register = Message::RegisterHost {
        host_id: config.host_id.clone(),
        vps_secret: config.secret.clone(),
        lan_addrs: addresses,
    }
    .encode()?;
    wire.set_read_timeout(Some(Duration::from_millis(30)))?;
    thread::spawn(move || {
        if let Err(e) = host_loop(wire, config, &token, backend, register) {
            eprintln!("[host-vps] {e}")
        }
    });
    Ok(())
}
fn host_loop(
    wire: UdpSocket,
    config: Config,
    token: &str,
    backend: SocketAddr,
    register: Vec<u8>,
) -> io::Result<()> {
    let mut last = Instant::now() - Duration::from_secs(10);
    let mut acknowledged = false;
    let mut awaiting_ack = false;
    let mut missed_acks: u8 = 0;
    let mut vps_error_reported = false;
    let mut last_public_addr: Option<SocketAddr> = None;
    let mut buffer = [0; 2048];
    let mut matched = std::collections::HashMap::<u64, Instant>::new();
    let mut sessions: Vec<(
        Route,
        mpsc::SyncSender<(Vec<u8>, SocketAddr)>,
        thread::JoinHandle<()>,
    )> = Vec::new();
    let mut pending: Vec<(
        Vec<Route>,
        [u8; 32],
        [u8; 16],
        Vec<u8>,
        CipherState,
        Instant,
    )> = Vec::new();
    loop {
        sessions.retain(|(_, _, worker)| !worker.is_finished());
        matched.retain(|_, seen| seen.elapsed() < Duration::from_secs(10));
        pending.retain(|entry| entry.5.elapsed() < Duration::from_secs(4));
        if last.elapsed()
            >= if acknowledged {
                Duration::from_secs(10)
            } else {
                Duration::from_secs(3)
            }
        {
            if awaiting_ack {
                missed_acks = missed_acks.saturating_add(1);
                if missed_acks >= 2 && !vps_error_reported {
                    eprintln!("[host-vps] El VPS no responde. Revisa el puerto UDP 38810 del VPS.");
                    vps_error_reported = true;
                }
            }
            awaiting_ack = true;
            wire.send_to(&register, config.vps)?;
            last = Instant::now()
        }
        let Ok((n, src)) = wire.recv_from(&mut buffer) else {
            continue;
        };
        if src == config.vps {
            match Message::decode(&buffer[..n]) {
                Ok(Message::RegisterAck {
                    ok,
                    public_addr,
                    reason,
                }) => {
                    awaiting_ack = false;
                    missed_acks = 0;
                    if ok {
                        if !acknowledged
                            || last_public_addr != Some(public_addr)
                            || vps_error_reported
                        {
                            println!(
                                "[host-vps] registered host_id={} public={public_addr}",
                                config.host_id
                            );
                        }
                        acknowledged = true;
                        vps_error_reported = false;
                        last_public_addr = Some(public_addr);
                    } else {
                        vps_error_reported = true;
                        eprintln!("[host-vps] {reason}");
                    }
                    continue;
                }
                Ok(Message::MatchReady {
                    relay_token,
                    peer_public_addr,
                    peer_lan_addrs,
                }) => {
                    matched.insert(relay_token, Instant::now());
                    for addr in peer_lan_addrs.into_iter().chain([peer_public_addr]) {
                        let _ = wire.send_to(b"VKH1\0", addr);
                    }
                    continue;
                }
                _ => {}
            }
        }
        let Some((wrapped, p)) = unwrap(&buffer[..n], src, config.vps) else {
            continue;
        };
        if let Some((_, sender, _)) = sessions
            .iter()
            .find(|(route, _, _)| route.accepts(src, wrapped))
        {
            let _ = sender.try_send((buffer[..n].to_vec(), src));
            continue;
        }
        if sessions.len() >= 4
            || matched.is_empty()
            || wrapped.is_some_and(|token| !matched.contains_key(&token))
        {
            continue;
        }
        if let Some((mode, public, nonce)) = parse_key(p, 1) {
            if (mode == 3) != wrapped.is_some() {
                continue;
            }
            let route = Route {
                addr: src,
                relay: wrapped,
                mode,
            };
            if let Some((routes, peer, old_nonce, resp, _, _)) = pending
                .iter_mut()
                .find(|e| e.0[0].mode == mode && e.1 == public && e.2 == nonce)
            {
                if routes[0].mode == mode && *peer == public && *old_nonce == nonce {
                    if !routes.contains(&route) && routes.len() < 32 {
                        routes.push(route);
                    }
                    let _ = route.send(&wire, resp);
                    continue;
                }
            }
            let key = E2eKeypair::new();
            let Ok(mut cipher) =
                derive_session_keys(&key.secret, public, token, key.nonce, nonce, true)
            else {
                continue;
            };
            let resp = response(&key, &mut cipher, mode)?;
            route.send(&wire, &resp)?;
            if pending.len() < 16 {
                pending.push((vec![route], public, nonce, resp, cipher, Instant::now()));
            }
            continue;
        }
        if let Some(index) = pending
            .iter()
            .position(|entry| entry.0.iter().any(|r| r.accepts(src, wrapped)))
        {
            let entry = &mut pending[index];
            let route = entry
                .0
                .iter()
                .copied()
                .find(|r| r.accepts(src, wrapped))
                .unwrap();
            if entry.4.open(p).is_ok_and(|plain| plain == probe(2)) {
                let (_, _, _, _, mut cipher, _) = pending.swap_remove(index);
                send_encrypted(&wire, route, &mut cipher, &probe(3))?;
                println!("[host-vps] transport={} e2e=true", route.label());
                let (sender, receiver) = mpsc::sync_channel(8192);
                let wire = wire.try_clone()?;
                let vps = config.vps;
                let worker = thread::spawn(move || {
                    let result = (|| -> io::Result<()> {
                        let stream = TcpStream::connect_timeout(&backend, Duration::from_secs(2))?;
                        let udp = socket()?;
                        udp.connect(backend)?;
                        let stop = AtomicBool::new(false);
                        bridge_loop(
                            &wire,
                            route,
                            cipher,
                            stream,
                            udp,
                            Some(backend),
                            None,
                            vps,
                            &stop,
                            None,
                            Some(receiver),
                        )
                    })();
                    if let Err(e) = result {
                        eprintln!("[host-vps] session ended: {e}");
                    }
                });
                sessions.push((route, sender, worker));
            }
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn bridge_loop(
    wire: &UdpSocket,
    route: Route,
    mut cipher: CipherState,
    mut tcp: TcpStream,
    udp: UdpSocket,
    mut endpoint: Option<SocketAddr>,
    client_port: Option<u16>,
    vps: SocketAddr,
    stop: &AtomicBool,
    register: Option<&[u8]>,
    incoming: Option<mpsc::Receiver<(Vec<u8>, SocketAddr)>>,
) -> io::Result<()> {
    if incoming.is_none() {
        wire.set_nonblocking(true)?;
    }
    udp.set_nonblocking(true)?;
    tcp.set_nonblocking(false)?;
    tcp.set_nodelay(true)?;
    tcp.set_write_timeout(Some(Duration::from_millis(500)))?;
    let mut reader = tcp.try_clone()?;
    let (tx, rx) = mpsc::sync_channel(256);
    let reader_handle = thread::spawn(move || {
        while let Ok(message) = ControlMsg::read_from(&mut reader) {
            if tx.send(message).is_err() {
                break;
            }
        }
    });
    let result = (|| -> io::Result<()> {
        let mut reliable = Reliable::default();
        let mut buffer = [0; 2048];
        let mut local = [0; 2048];
        let mut last_seen = Instant::now();
        let mut last_probe = Instant::now();
        let mut last_reg = Instant::now();
        let mut closing = None;
        let mut pre_endpoint: Vec<Vec<u8>> = Vec::new();
        loop {
            let mut busy = false;
            for _ in 0..64 {
                match rx.try_recv() {
                    Ok(msg) => {
                        reliable.enqueue(&msg)?;
                        busy = true
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        closing.get_or_insert(Instant::now());
                        break;
                    }
                }
            }
            if stop.load(Ordering::Acquire) {
                closing.get_or_insert(Instant::now());
            }
            for p in reliable.poll(Instant::now()) {
                send_encrypted(wire, route, &mut cipher, &p)?;
                busy = true
            }
            for _ in 0..256 {
                match udp.recv_from(&mut local) {
                    Ok((n, src)) => {
                        if endpoint.is_none() {
                            endpoint = Some(src);
                            for p in pre_endpoint.drain(..) {
                                let _ = udp.send_to(&p, src);
                            }
                        }
                        if endpoint == Some(src) {
                            send_encrypted(wire, route, &mut cipher, &local[..n])?;
                            busy = true
                        }
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::ConnectionReset
                        ) =>
                    {
                        break
                    }
                    Err(e) => return Err(e),
                }
            }
            for _ in 0..256 {
                let received = if let Some(incoming) = incoming.as_ref() {
                    match incoming.try_recv() {
                        Ok((packet, src)) => {
                            let n = packet.len();
                            buffer[..n].copy_from_slice(&packet);
                            Ok((n, src))
                        }
                        Err(_) => Err(io::ErrorKind::WouldBlock.into()),
                    }
                } else {
                    wire.recv_from(&mut buffer)
                };
                match received {
                    Ok((n, src)) => {
                        let Some((wrapped, p)) = unwrap(&buffer[..n], src, vps) else {
                            continue;
                        };
                        if !route.accepts(src, wrapped) {
                            continue;
                        }
                        let Ok(plain) = cipher.open(p) else { continue };
                        last_seen = Instant::now();
                        busy = true;
                        let Ok(h) = UdpHeader::decode(&plain) else {
                            continue;
                        };
                        match h.kind {
                            UdpKind::SessionProbe => match h.flags {
                                2 => send_encrypted(wire, route, &mut cipher, &probe(3))?,
                                4 => return Ok(()),
                                _ => {}
                            },
                            UdpKind::ControlReliable | UdpKind::ControlAck => {
                                let (acks, messages) = reliable.receive(&plain)?;
                                for mut msg in messages {
                                    if let (Some(port), ControlMsg::HandshakeAck { udp_port, .. }) =
                                        (client_port, &mut msg)
                                    {
                                        *udp_port = port
                                    }
                                    if closing.is_none() {
                                        if let Err(e) = msg.write_to(&mut tcp) {
                                            if matches!(
                                                e.kind(),
                                                io::ErrorKind::ConnectionReset
                                                    | io::ErrorKind::BrokenPipe
                                                    | io::ErrorKind::NotConnected
                                            ) {
                                                closing.get_or_insert(Instant::now());
                                            } else {
                                                return Err(e);
                                            }
                                        }
                                    }
                                }
                                for ack in acks {
                                    send_encrypted(wire, route, &mut cipher, &ack)?;
                                }
                            }
                            _ => {
                                if let Some(endpoint) = endpoint {
                                    let _ = udp.send_to(&plain, endpoint);
                                } else if pre_endpoint.len() < 32 {
                                    pre_endpoint.push(plain)
                                }
                            }
                        }
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::ConnectionReset
                        ) =>
                    {
                        break
                    }
                    Err(e) => return Err(e),
                }
            }
            if last_probe.elapsed() >= Duration::from_millis(500) {
                send_encrypted(wire, route, &mut cipher, &probe(0))?;
                last_probe = Instant::now();
            }
            if let Some(reg) = register {
                if last_reg.elapsed() >= Duration::from_secs(10) {
                    wire.send_to(reg, vps)?;
                    last_reg = Instant::now();
                }
            }
            if last_seen.elapsed() > Duration::from_secs(3) {
                return Err(error("encrypted peer timed out"));
            }
            if closing.is_some_and(|at| at.elapsed() > Duration::from_millis(250)) {
                for _ in 0..3 {
                    let _ = send_encrypted(wire, route, &mut cipher, &probe(4));
                }
                return Ok(());
            }
            if !busy {
                thread::sleep(Duration::from_micros(150));
            }
        }
    })();
    let _ = tcp.shutdown(Shutdown::Both);
    drop(rx);
    let _ = reader_handle.join();
    result
}
