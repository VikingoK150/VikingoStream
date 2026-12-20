use crate::*;
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use vikingo_proto::{
    ControlMsg, UdpHeader, UdpKind, DEFAULT_PORT, MAX_UDP_PAYLOAD, UDP_HEADER_LEN,
};

fn parse_args() -> (String, String) {
    let mut bind = format!("0.0.0.0:{DEFAULT_PORT}");
    let mut token = "vikingo-lan".to_string();
    let mut args = crate::cli_args().iter().cloned();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => {
                if let Some(v) = args.next() {
                    bind = v;
                }
            }
            "--token" => {
                if let Some(v) = args.next() {
                    token = v;
                }
            }
            _ => {}
        }
    }
    (bind, token)
}

pub(crate) type Destinations = Arc<Mutex<Vec<SocketAddr>>>;

pub(crate) fn fanout(
    socket: &UdpSocket,
    packet: &[u8],
    targets: &Destinations,
) -> std::io::Result<()> {
    for &addr in targets.lock().unwrap().iter() {
        let _ = socket.send_to(packet, addr);
    }
    Ok(())
}

type MicQueue = Arc<Mutex<Option<Arc<Mutex<std::collections::VecDeque<u8>>>>>>;

struct Client {
    id: u32,
    name: String,
    peer: std::net::IpAddr,
    endpoint: Option<SocketAddr>,
    cookie: u32,
    legacy_udp: bool,
    monitor_info: bool,
    connection: TcpStream,
    writer: Arc<Mutex<TcpStream>>,
    gamepad_slot: Option<usize>,
    allow_input: bool,
    allow_gamepad: bool,
    input: Option<input::Injector>,
    gamepad: Option<gamepad::GamepadTarget>,
    pad_failed: bool,
    video_active: bool,
    mic: MicQueue,
}

#[derive(Default)]
struct ClientRegistry {
    next_id: u32,
    clients: Vec<Client>,
    video: Option<video::Backend>,
    audio: Option<audio::AudioStream>,
    clipboard: Option<clipboard::ClipboardSession>,
    clipboard_writers: clipboard::ClipboardWriters,
    video_targets: Destinations,
    audio_targets: Destinations,
    format: Option<(u16, u16, u8, u8)>,
}
impl ClientRegistry {
    fn send_monitor_info(&self, id: Option<u32>) {
        if let Some((current, count)) = video_native::monitor_info() {
            println!("[host-monitor] {current}/{count}");
            for client in &self.clients {
                if client.monitor_info && client.video_active && id.is_none_or(|id| id == client.id)
                {
                    let _ = ControlMsg::MonitorInfo { current, count }
                        .write_to(&mut *client.writer.lock().unwrap());
                }
            }
        }
    }
    fn switch_monitor(&mut self, requested: u8, socket: Arc<UdpSocket>) {
        use std::sync::atomic::Ordering;
        let Some((current, count)) = video_native::monitor_info() else {
            return;
        };
        let next = if requested == 255 {
            (current + 1) % count
        } else {
            requested
        };
        if next >= count || next == current {
            return;
        }
        if let Some(video::Backend::Native(native)) = &self.video {
            if let Err(error) = native.switch_monitor(next as usize) {
                eprintln!("[host-monitor] {error}");
                return;
            }
        } else if let (Some(old), Some((width, height, fps, bitrate))) =
            (self.video.take(), self.format)
        {
            let codec = old.codec();
            drop(old);
            video_native::ACTIVE_MONITOR.store(next as usize, Ordering::Release);
            let start = |index| {
                video_native::ACTIVE_MONITOR.store(index as usize, Ordering::Release);
                video::Backend::start(
                    socket.clone(),
                    self.video_targets.clone(),
                    fps,
                    bitrate,
                    width as u32,
                    height as u32,
                    codec,
                )
                .and_then(|video| {
                    if video.codec() == codec {
                        Ok(video)
                    } else {
                        Err(std::io::Error::other("codec changed"))
                    }
                })
            };
            self.video = match start(next) {
                Ok(video) => Some(video),
                Err(error) => {
                    eprintln!("[host-monitor] {error}");
                    start(current).ok()
                }
            };
        } else {
            video_native::ACTIVE_MONITOR.store(next as usize, Ordering::Release);
        }
        for client in &mut self.clients {
            if let Some(input) = &mut client.input {
                input.update_monitor();
            }
        }
        if let Some(video) = &self.video {
            video.request_keyframe();
        }
        self.send_monitor_info(None);
    }
    fn free_slot(&self) -> Option<usize> {
        (0..4).find(|slot| !self.clients.iter().any(|c| c.gamepad_slot == Some(*slot)))
    }
    fn set_permissions(&mut self, id: u32, allow_input: bool, allow_gamepad: bool) {
        let free_slot = self.free_slot();
        if let Some(client) = self.clients.iter_mut().find(|c| c.id == id) {
            client.allow_input = allow_input;
            client.allow_gamepad = allow_gamepad;
            if allow_input && client.input.is_none() {
                client.input = Some(input::Injector::new());
            }
            if !allow_input {
                client.input.take();
            }
            if !allow_gamepad {
                client.gamepad.take();
                client.gamepad_slot = None;
            } else if client.gamepad_slot.is_none() {
                client.gamepad_slot = free_slot;
                client.pad_failed = false;
            }
            self.publish();
        }
    }
    fn kick(&mut self, id: u32) {
        if let Some(client) = self.clients.iter().find(|c| c.id == id) {
            let _ = ControlMsg::Kicked.write_to(&mut *client.writer.lock().unwrap());
            let _ = client.connection.shutdown(std::net::Shutdown::Both);
        }
        self.remove(id);
    }
    fn publish(&self) {
        let clients: Vec<_> = self
            .clients
            .iter()
            .map(|c| {
                serde_json::json!({
                    "id": c.id, "name": c.name, "input": c.allow_input, "gamepad": c.allow_gamepad,
                    "slot": c.gamepad_slot.map(|slot|slot+1)
                })
            })
            .collect();
        println!("[host-clients] {}", serde_json::json!({"clients": clients}));
    }
    fn unsubscribe(&mut self, id: u32, video: bool, audio: bool) {
        if let Some(addr) = self
            .clients
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.endpoint)
        {
            if video {
                self.video_targets.lock().unwrap().retain(|a| *a != addr);
            }
            if audio {
                self.audio_targets.lock().unwrap().retain(|a| *a != addr);
            }
        }
        if video {
            self.clipboard_writers
                .lock()
                .unwrap()
                .retain(|(client_id, _)| *client_id != id);
            if self.clipboard_writers.lock().unwrap().is_empty() {
                self.clipboard.take();
            }
        }
        if self.video_targets.lock().unwrap().is_empty() {
            self.video.take();
            self.format = None;
        }
        if self.audio_targets.lock().unwrap().is_empty() {
            self.audio.take();
        }
    }
    fn remove(&mut self, id: u32) {
        if !self.clients.iter().any(|c| c.id == id) {
            return;
        }
        self.unsubscribe(id, true, true);
        self.clients.retain(|c| c.id != id);
        self.publish();
    }
}

fn handle_client(
    mut stream: TcpStream,
    expected_token: &str,
    udp_sock: Arc<UdpSocket>,
    registry: Arc<Mutex<ClientRegistry>>,
) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let Ok(peer) = stream.peer_addr() else { return };
    let Ok(ControlMsg::HandshakeReq { token, client_name }) = ControlMsg::read_from(&mut stream)
    else {
        return;
    };
    let mut state = registry.lock().unwrap();
    if token != expected_token || state.clients.len() >= 4 {
        let _ = ControlMsg::HandshakeAck {
            accepted: false,
            udp_port: 0,
            reason: if token != expected_token {
                "invalid token"
            } else {
                "host full"
            }
            .into(),
        }
        .write_to(&mut stream);
        return;
    }
    let Ok(connection) = stream.try_clone() else {
        return;
    };
    let _ = stream.set_read_timeout(None);
    state.next_id = state.next_id.wrapping_add(1);
    let id = state.next_id;
    let cookie = rand::random::<u32>().max(1);
    let mic_queue: MicQueue = Default::default();
    let allow_input = !crate::cli_args().iter().any(|a| a == "--no-input");
    let allow_gamepad = !crate::cli_args().iter().any(|a| a == "--no-gamepad");
    let gamepad_slot = if allow_gamepad {
        state.free_slot()
    } else {
        None
    };
    let Ok(writer_stream) = stream.try_clone() else {
        return;
    };
    let writer = Arc::new(Mutex::new(writer_stream));
    let legacy_udp = !client_name.starts_with("VikingoStream/2.5:");
    let name = client_name
        .strip_prefix("VikingoStream/2.5:")
        .unwrap_or(&client_name)
        .trim_end_matches(" [monitor-v2.8]")
        .to_owned();
    state.clients.push(Client {
        id,
        name,
        legacy_udp,
        monitor_info: client_name.ends_with(" [monitor-v2.8]"),
        peer: peer.ip(),
        endpoint: None,
        cookie,
        connection,
        writer: writer.clone(),
        gamepad_slot,
        allow_input,
        allow_gamepad,
        input: allow_input.then(input::Injector::new),
        gamepad: None,
        pad_failed: false,
        video_active: false,
        mic: mic_queue.clone(),
    });
    state.publish();
    drop(state);
    if (ControlMsg::HandshakeAck {
        accepted: true,
        udp_port: udp_sock
            .local_addr()
            .map(|a| a.port())
            .unwrap_or(DEFAULT_PORT),
        reason: format!("ok:{cookie}"),
    })
    .write_to(&mut stream)
    .is_err()
    {
        registry.lock().unwrap().remove(id);
        return;
    }
    let clipboard_enabled = !crate::cli_args().iter().any(|arg| arg == "--no-clipboard");

    let mut cursor: Option<cursor::CursorSession> = None;

    let _ = writer
        .lock()
        .unwrap()
        .set_write_timeout(Some(Duration::from_millis(500)));
    let mut mic_session = None;
    let audio_enabled = !crate::cli_args().iter().any(|arg| arg == "--no-audio");
    while let Ok(message) = ControlMsg::read_from(&mut stream) {
        let mut state = registry.lock().unwrap();
        let Some(index) = state.clients.iter().position(|c| c.id == id) else {
            break;
        };
        let addr = state.clients[index].endpoint;
        let requested_codec = match &message {
            ControlMsg::StartVideoCodec { codec, .. } => Some(*codec),
            _ => None,
        };
        match message {
            ControlMsg::StartLoadTest {
                target_mbps,
                duration_secs,
            } => {
                drop(state);
                if let Some(addr) = addr {
                    run_udp_load_test(&udp_sock, addr, target_mbps, duration_secs);
                }
            }
            ControlMsg::StartVideo {
                width,
                height,
                fps,
                bitrate_mbps,
            }
            | ControlMsg::StartVideoCodec {
                width,
                height,
                fps,
                bitrate_mbps,
                ..
            } => {
                if !matches!((width, height), (1920, 1080) | (1280, 720))
                    || !matches!(fps, 30 | 60 | 120)
                    || bitrate_mbps == 0
                {
                    break;
                }
                let Some(addr) = addr else { continue };
                let format = (width, height, fps, bitrate_mbps);
                if state.format.is_some_and(|f| f != format) {
                    eprintln!("[host-video] requested format differs from active stream");
                    break;
                }
                if state
                    .video
                    .as_ref()
                    .is_some_and(|v| v.codec() == 1 && requested_codec != Some(1))
                {
                    break;
                }
                {
                    let mut targets = state.video_targets.lock().unwrap();
                    if !targets.contains(&addr) {
                        targets.push(addr);
                    }
                }
                if let Some(video) = state.video.as_ref() {
                    video.request_keyframe();
                } else {
                    match video::Backend::start(
                        udp_sock.clone(),
                        state.video_targets.clone(),
                        fps,
                        bitrate_mbps,
                        width as u32,
                        height as u32,
                        requested_codec.unwrap_or(0),
                    ) {
                        Ok(video) => {
                            state.video = Some(video);
                            state.format = Some(format);
                        }
                        Err(error) => {
                            eprintln!("[host-video] failed to start: {error}");
                            break;
                        }
                    }
                }
                state.clients[index].video_active = true;
                if state.clients[index].allow_input && state.clients[index].input.is_none() {
                    state.clients[index].input = Some(input::Injector::new());
                }
                if let Some(codec) = requested_codec {
                    let actual = state.video.as_ref().map(|v| v.codec()).unwrap_or(0);
                    if (ControlMsg::VideoCodec { codec: actual })
                        .write_to(&mut *writer.lock().unwrap())
                        .is_err()
                    {
                        break;
                    }
                    if codec != actual {
                        println!("[host-video] requested HEVC unavailable; fallback H.264");
                    }
                }
                state.send_monitor_info(Some(id));
                if clipboard_enabled {
                    {
                        let mut targets = state.clipboard_writers.lock().unwrap();
                        if !targets.iter().any(|(client_id, _)| *client_id == id) {
                            targets.push((id, writer.clone()));
                        }
                    }
                    if state.clipboard.is_none() {
                        state.clipboard = Some(clipboard::ClipboardSession::start_shared(
                            state.clipboard_writers.clone(),
                        ));
                    }
                }
                if cursor.is_none() && state.clients[index].allow_input {
                    cursor = Some(cursor::CursorSession::start(writer.clone()));
                }
            }
            ControlMsg::SwitchMonitor { index: requested } if state.clients[index].allow_input => {
                state.switch_monitor(requested, udp_sock.clone());
            }
            ControlMsg::StartAudio {
                sample_rate: 48000,
                channels: 2,
                frame_ms: 5,
            } if audio_enabled => {
                if let Some(addr) = addr {
                    {
                        let mut targets = state.audio_targets.lock().unwrap();
                        if !targets.contains(&addr) {
                            targets.push(addr);
                        }
                    }
                    if state.audio.is_none() {
                        state.audio = Some(audio::AudioStream::start(
                            udp_sock.clone(),
                            state.audio_targets.clone(),
                        ));
                    }
                }
            }
            ControlMsg::ClipboardText { text } if state.clients[index].allow_input => {
                if let Some(clipboard) = state.clipboard.as_ref() {
                    let _ = clipboard.incoming.send(text);
                }
            }
            ControlMsg::SetBitrate { bitrate_mbps } => {
                if state.video_targets.lock().unwrap().len() == 1 {
                    if let Some(video) = state.video.as_ref() {
                        video.set_bitrate(bitrate_mbps);
                    }
                }
            }
            ControlMsg::StartMic {
                sample_rate: 48000,
                channels: 1,
                frame_ms: 5,
            } => {
                mic_session.take();
                mic_queue.lock().unwrap().take();
                if let Some(name) = crate::cli_args()
                    .windows(2)
                    .find(|p| p[0] == "--mic-output-device")
                    .map(|p| p[1].clone())
                    .filter(|n| !n.is_empty())
                {
                    let queue = Arc::new(Mutex::new(std::collections::VecDeque::new()));
                    *mic_queue.lock().unwrap() = Some(queue.clone());
                    mic_session = Some(mic::MicSession::playback(name, queue));
                }
            }
            ControlMsg::StopMic => {
                mic_session.take();
                mic_queue.lock().unwrap().take();
            }
            ControlMsg::StopAudio => state.unsubscribe(id, false, true),
            ControlMsg::KeyEvent {
                scancode,
                extended,
                pressed,
            } => {
                if let Some(injector) = state.clients[index].input.as_mut() {
                    injector.key(scancode, extended, pressed);
                }
            }
            ControlMsg::StopVideo => {
                cursor.take();

                state.unsubscribe(id, true, false);
                state.clients[index].video_active = false;
                state.clients[index].input.take();
                state.clients[index].gamepad.take();
            }
            ControlMsg::RequestKeyframe => {
                if let Some(video) = state.video.as_ref() {
                    video.request_keyframe();
                }
            }
            _ => {}
        }
    }
    registry.lock().unwrap().remove(id);
    println!("[host] client {id} disconnected");
}
fn run_udp_load_test(sock: &UdpSocket, addr: SocketAddr, target_mbps: u32, duration_secs: u32) {
    println!("[host] starting UDP load test -> {addr} at {target_mbps} Mbps for {duration_secs}s");
    let pkt_size = UDP_HEADER_LEN + MAX_UDP_PAYLOAD;
    let mut pkt = vec![0xABu8; pkt_size];
    let bytes_per_sec = (target_mbps as f64) * 1_000_000.0 / 8.0;
    let pkts_per_sec = bytes_per_sec / (pkt_size as f64);
    let interval = Duration::from_secs_f64(1.0 / pkts_per_sec);

    let start = Instant::now();
    let total_dur = Duration::from_secs(duration_secs as u64);
    let mut next_send = start;
    let mut seq: u32 = 0;
    let mut sec_start = start;
    let mut sec_bytes: u64 = 0;

    while start.elapsed() < total_dur {
        let now = Instant::now();
        if now < next_send {
            let rem = next_send - now;
            if rem > Duration::from_micros(1500) {
                thread::sleep(rem - Duration::from_micros(500));
            }
            while Instant::now() < next_send {
                std::hint::spin_loop();
            }
        }
        next_send += interval;

        let hdr = UdpHeader {
            kind: UdpKind::LoadTest,
            flags: 0,
            chunk_idx: 0,
            chunk_count: 1,
            seq_or_frame: seq,
            timestamp_us: start.elapsed().as_micros() as u64,
        };
        let _ = hdr.encode(&mut pkt[..UDP_HEADER_LEN]);
        if sock.send_to(&pkt, addr).is_ok() {
            sec_bytes += pkt_size as u64;
        }
        seq = seq.wrapping_add(1);

        if sec_start.elapsed() >= Duration::from_secs(1) {
            let mbps = (sec_bytes as f64 * 8.0) / (sec_start.elapsed().as_secs_f64() * 1_000_000.0);
            println!("[host] tx_mbps={mbps:.2} seq={seq}");
            sec_start = Instant::now();
            sec_bytes = 0;
        }
    }
    println!("[host] UDP load test finished, total_packets={seq}");
}

pub fn run_cli(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    CLI_ARGS
        .set(args.to_vec())
        .map_err(|_| "CLI already initialized")?;
    let _timer = TimerResolution::new();
    if crate::cli_args().iter().any(|arg| arg == "--list-monitors") {
        for monitor in video_native::monitor_names() {
            println!("{monitor}");
        }
        return Ok(());
    }
    let vps_config = match vikingo_proto::remote::Config::parse(crate::cli_args()) {
        Ok(config) => config,
        Err(error) => {
            return Err(std::io::Error::other(error).into());
        }
    };
    let (bind, token) = parse_args();
    let tcp = TcpListener::bind(&bind)?;
    let udp = Arc::new(UdpSocket::bind(&bind)?);
    socket2::SockRef::from(&*udp).set_send_buffer_size(4 * 1024 * 1024)?;
    println!("[host] VikingoStream Host Stage 1 listening on {bind} (TCP+UDP)");

    let privacy = Arc::new(Mutex::new(None));
    if crate::cli_args().iter().any(|arg| arg == "--privacy-mode") {
        set_privacy(&mut privacy.lock().unwrap(), true);
    }
    let registry = Arc::new(Mutex::new(ClientRegistry::default()));
    let udp_registry = registry.clone();
    let udp_rx = udp.clone();
    thread::spawn(move || {
        let mut buf = [0u8; 2048];
        let mut resp = [0u8; UDP_HEADER_LEN];
        loop {
            let (len, src) = match udp_rx.recv_from(&mut buf) {
                Ok(packet) => packet,
                // Windows reports ICMP port-unreachable when a client closes its UDP socket.
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::Interrupted
                    ) =>
                {
                    continue
                }
                Err(error) => {
                    eprintln!("[host] UDP receive: {error}");
                    break;
                }
            };
            let Ok(hdr) = UdpHeader::decode(&buf[..len]) else {
                continue;
            };
            let mut state = udp_registry.lock().unwrap();
            let index = state.clients.iter().position(|c| c.endpoint == Some(src));
            if hdr.kind == UdpKind::Ping {
                let index = index
                    .or_else(|| {
                        state.clients.iter().position(|c| {
                            c.endpoint.is_none()
                                && c.peer == src.ip()
                                && c.cookie == hdr.seq_or_frame
                        })
                    })
                    .or_else(|| {
                        let mut candidates = state.clients.iter().enumerate().filter(|(_, c)| {
                            c.legacy_udp && c.endpoint.is_none() && c.peer == src.ip()
                        });
                        let first = candidates.next().map(|(i, _)| i);
                        if hdr.seq_or_frame == 0 && candidates.next().is_none() {
                            first
                        } else {
                            None
                        }
                    });
                if let Some(index) = index {
                    state.clients[index].endpoint = Some(src);
                    let pong = UdpHeader {
                        kind: UdpKind::Pong,
                        ..hdr
                    };
                    if pong.encode(&mut resp).is_ok() {
                        let _ = udp_rx.send_to(&resp, src);
                    }
                    let client = &mut state.clients[index];
                    if client.video_active
                        && client.allow_gamepad
                        && !client.pad_failed
                        && client.gamepad.is_none()
                    {
                        match gamepad::GamepadTarget::new(udp_rx.clone(), src) {
                            Ok(target) => client.gamepad = Some(target),
                            Err(error) => {
                                eprintln!("[host-gamepad] ViGEmBus unavailable: {error}");
                                client.pad_failed = true;
                            }
                        }
                    }
                }
                continue;
            }
            let Some(index) = index else { continue };
            let client = &mut state.clients[index];
            if hdr.kind == UdpKind::MicPcm {
                if let (Some(queue), Some((_seq, pcm))) = (
                    client.mic.lock().unwrap().as_ref(),
                    vikingo_proto::v11::mic_unpack(&buf[..len]),
                ) {
                    let mut queue = queue.lock().unwrap();
                    queue.extend(pcm);
                    if queue.len() > 3360 {
                        let excess = queue.len() - 1920;
                        queue.drain(..excess);
                    }
                }
            }
            if hdr.kind == UdpKind::InputState {
                if let Some(value) =
                    vikingo_proto::input::InputState::decode(&buf[UDP_HEADER_LEN..len])
                {
                    if let vikingo_proto::input::InputState::Gamepad(report) = value {
                        if client.video_active && client.allow_gamepad && !client.pad_failed {
                            if client.gamepad.is_none() {
                                match gamepad::GamepadTarget::new(udp_rx.clone(), src) {
                                    Ok(target) => client.gamepad = Some(target),
                                    Err(e) => {
                                        eprintln!("[host-gamepad] ViGEmBus unavailable: {e}");
                                        client.pad_failed = true;
                                    }
                                }
                            }
                            if let Some(target) = client.gamepad.as_mut() {
                                target.update(report);
                            }
                        }
                    } else if let Some(injector) = client.input.as_mut() {
                        injector.input(value);
                    }
                }
            }
        }
    });
    let shutdown = Arc::new(std::sync::atomic::AtomicBool::new(false));
    if let Some(config) = vps_config {
        let mut backend = match tcp.local_addr() {
            Ok(addr) => addr,
            Err(error) => {
                return Err(error.into());
            }
        };
        if backend.ip().is_unspecified() {
            backend.set_ip(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
        }
        if let Err(error) = vikingo_proto::remote::start_host(
            config,
            token.clone(),
            backend,
            ui_common::local_ips(),
        ) {
            return Err(std::io::Error::other(format!(
                "No se pudo iniciar el registro VPS: {error}"
            ))
            .into());
        }
    }
    let mut workers = Vec::new();
    if crate::cli_args().iter().any(|arg| arg == "--ui-stop-stdin") {
        let flag = shutdown.clone();
        let registry = registry.clone();
        let control_udp = udp.clone();
        let privacy = privacy.clone();
        thread::spawn(move || {
            use std::io::BufRead;
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                let mut state = registry.lock().unwrap();
                let parts: Vec<_> = line.split_whitespace().collect();
                match parts.as_slice() {
                    ["PERM", id, input, pad]
                        if matches!(*input, "0" | "1") && matches!(*pad, "0" | "1") =>
                    {
                        if let Ok(id) = id.parse() {
                            state.set_permissions(id, *input == "1", *pad == "1");
                        }
                    }
                    ["KICK", id] => {
                        if let Ok(id) = id.parse() {
                            state.kick(id);
                        }
                    }
                    ["PRIVACY", value] => set_privacy(&mut privacy.lock().unwrap(), *value == "1"),
                    ["MONITOR", index] => {
                        if let Ok(index) = index.parse() {
                            state.switch_monitor(index, control_udp.clone());
                        }
                    }
                    ["STOP"] | ["stop"] => break,
                    _ => {}
                }
            }
            flag.store(true, std::sync::atomic::Ordering::Release);
            for c in &registry.lock().unwrap().clients {
                let _ = c.connection.shutdown(std::net::Shutdown::Both);
            }
        });
    }
    tcp.set_nonblocking(true)?;
    while !shutdown.load(std::sync::atomic::Ordering::Acquire) {
        match tcp.accept() {
            Ok((stream, _)) => {
                let token = token.clone();
                let udp = udp.clone();
                let registry = registry.clone();
                let _ = stream.set_nonblocking(false);
                workers.push(thread::spawn(move || {
                    handle_client(stream, &token, udp, registry)
                }));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10))
            }
            Err(e) => eprintln!("[host] accept error: {e}"),
        }
        workers.retain(|w| !w.is_finished());
    }
    for worker in workers {
        let _ = worker.join();
    }
    Ok(())
}

fn set_privacy(privacy: &mut Option<privacy::Privacy>, enabled: bool) {
    privacy.take();
    if !enabled {
        println!("[host-privacy] disabled");
    }
    if enabled {
        match privacy::Privacy::start() {
            Ok(window) => *privacy = Some(window),
            Err(error) => eprintln!(
                "[host-privacy] Modo privacidad requiere Windows 10 2004 o superior: {error}"
            ),
        }
    }
}
struct TimerResolution(bool);
impl TimerResolution {
    fn new() -> Self {
        Self(unsafe { windows::Win32::Media::timeBeginPeriod(1) == 0 })
    }
}
impl Drop for TimerResolution {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                let _ = windows::Win32::Media::timeEndPeriod(1);
            }
        }
    }
}

#[test]
fn udp_fanout_to_two_receivers() {
    let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
    let a = UdpSocket::bind("127.0.0.1:0").unwrap();
    let b = UdpSocket::bind("127.0.0.1:0").unwrap();
    let targets = Arc::new(Mutex::new(vec![
        a.local_addr().unwrap(),
        b.local_addr().unwrap(),
    ]));
    fanout(&sender, b"video", &targets).unwrap();
    for receiver in [a, b] {
        receiver
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut data = [0; 8];
        let (n, _) = receiver.recv_from(&mut data).unwrap();
        assert_eq!(&data[..n], b"video");
    }
}

#[test]
fn registry_capacity_permissions_and_kick() {
    let privacy = Arc::new(Mutex::new(None));
    if crate::cli_args().iter().any(|arg| arg == "--privacy-mode") {
        set_privacy(&mut privacy.lock().unwrap(), true);
    }
    let registry = Arc::new(Mutex::new(ClientRegistry::default()));
    let udp = Arc::new(UdpSocket::bind("127.0.0.1:0").unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let mut clients = Vec::new();
    let mut workers = Vec::new();
    for i in 0..5 {
        let mut client = TcpStream::connect(addr).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let (server, _) = listener.accept().unwrap();
        let state = registry.clone();
        let udp = udp.clone();
        workers.push(thread::spawn(move || {
            handle_client(server, "test", udp, state)
        }));
        ControlMsg::HandshakeReq {
            token: "test".into(),
            client_name: format!("player {i}"),
        }
        .write_to(&mut client)
        .unwrap();
        let ack = ControlMsg::read_from(&mut client).unwrap();
        assert!(matches!(ack,ControlMsg::HandshakeAck{accepted,..} if accepted==(i<4)));
        clients.push(client);
    }
    {
        let mut state = registry.lock().unwrap();
        assert_eq!(state.clients.len(), 4);
        assert_eq!(state.free_slot(), None);
        state.set_permissions(1, false, false);
        assert_eq!(state.free_slot(), Some(0));
        assert!(!state.clients[0].allow_input);
        assert!(!state.clients[0].allow_gamepad);
        assert!(state.clients[1].allow_input);
        state.kick(1);
    }
    assert_eq!(
        ControlMsg::read_from(&mut clients[0]).unwrap(),
        ControlMsg::Kicked
    );
    let kicked = clients.remove(0);
    let _ = kicked.shutdown(std::net::Shutdown::Both);
    drop(kicked);
    workers.remove(0).join().unwrap();
    assert_eq!(registry.lock().unwrap().clients.len(), 3);
    for client in &clients {
        let _ = client.shutdown(std::net::Shutdown::Both);
    }
    drop(clients);
    for worker in workers {
        worker.join().unwrap();
    }
    assert!(registry.lock().unwrap().clients.is_empty());
}
