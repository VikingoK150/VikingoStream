use rand::{rngs::OsRng, RngCore};
use std::{
    collections::HashMap,
    io,
    net::{SocketAddr, UdpSocket},
    time::{Duration, Instant},
};
use vikingo_proto::{crypto::relay_unwrap, rendezvous::Message};
fn relay_role(packet: &[u8]) -> Option<bool> {
    if packet.starts_with(b"VKE1") && packet.len() >= 36 {
        return Some(packet[19] & 0x80 != 0);
    }
    if packet.starts_with(b"VKH1") && packet.len() >= 54 {
        return match packet[4] {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        };
    }
    None
}
struct Host {
    addr: SocketAddr,
    lan: Vec<SocketAddr>,
    seen: Instant,
}
struct Session {
    host: SocketAddr,
    client: SocketAddr,
    seen: Instant,
}
struct Server {
    secret: String,
    hosts: HashMap<String, Host>,
    sessions: HashMap<u64, Session>,
}
impl Server {
    fn new(secret: String) -> Self {
        Self {
            secret,
            hosts: HashMap::new(),
            sessions: HashMap::new(),
        }
    }
    fn expire(&mut self, now: Instant) {
        self.hosts.retain(|id, h| {
            let keep = now.duration_since(h.seen) < Duration::from_secs(35);
            if !keep {
                println!("[rendezvous] host expired {id}")
            }
            keep
        });
        let prior = self.sessions.len();
        self.sessions
            .retain(|_, s| now.duration_since(s.seen) < Duration::from_secs(60));
        if self.sessions.len() != prior {
            println!(
                "[rendezvous] expired_sessions={} active_sessions={}",
                prior - self.sessions.len(),
                self.sessions.len()
            );
        }
    }
    fn process(
        &mut self,
        src: SocketAddr,
        packet: &[u8],
        now: Instant,
    ) -> Vec<(SocketAddr, Vec<u8>)> {
        self.expire(now);
        if let Some((token, inner)) = relay_unwrap(packet) {
            if !inner.starts_with(b"VKE1") && !inner.starts_with(b"VKH1") {
                return vec![];
            }
            let Some(s) = self.sessions.get_mut(&token) else {
                return vec![];
            };
            let dest = if src == s.host {
                s.client
            } else if src == s.client {
                s.host
            } else if src.ip() == s.host.ip()
                && (src.ip() != s.client.ip() || relay_role(inner) == Some(false))
            {
                s.host = src;
                s.client
            } else if src.ip() == s.client.ip()
                && (src.ip() != s.host.ip() || relay_role(inner) == Some(true))
            {
                s.client = src;
                s.host
            } else {
                return vec![];
            };
            s.seen = now;
            return vec![(dest, packet.to_vec())];
        }
        let Ok(msg) = Message::decode(packet) else {
            return vec![];
        };
        let mut out = vec![];
        let mut send = |dest, msg: Message| {
            if let Ok(p) = msg.encode() {
                out.push((dest, p))
            }
        };
        match msg {
            Message::RegisterHost {
                host_id,
                vps_secret,
                lan_addrs,
            } => {
                let secret_ok = self.secret.is_empty() || self.secret == vps_secret;
                let ok = secret_ok
                    && !host_id.is_empty()
                    && host_id.len() <= 128
                    && lan_addrs.len() <= 16
                    && (self.hosts.len() < 4096 || self.hosts.contains_key(&host_id));
                if ok {
                    let changed = self.hosts.get(&host_id).is_none_or(|host| host.addr != src);
                    if changed {
                        println!("[rendezvous] registered {host_id} public={src}")
                    }
                    self.hosts.insert(
                        host_id,
                        Host {
                            addr: src,
                            lan: lan_addrs,
                            seen: now,
                        },
                    );
                }
                send(
                    src,
                    Message::RegisterAck {
                        ok,
                        public_addr: src,
                        reason: if ok {
                            "".into()
                        } else {
                            if secret_ok {
                                "Registro VPS inválido.".into()
                            } else {
                                "Secreto VPS incorrecto.".into()
                            }
                        },
                    },
                )
            }
            Message::ConnectReq {
                host_id,
                vps_secret,
                lan_addrs,
            } => {
                if (!self.secret.is_empty() && self.secret != vps_secret) || lan_addrs.len() > 16 {
                    send(
                        src,
                        Message::ConnectErr {
                            reason: if !self.secret.is_empty() && self.secret != vps_secret {
                                "Secreto VPS incorrecto.".into()
                            } else {
                                "Solicitud VPS inválida.".into()
                            },
                        },
                    );
                    return out;
                }
                if let Some(host) = self.hosts.get(&host_id) {
                    if host.addr == src {
                        return out;
                    }
                    let existing = self
                        .sessions
                        .iter()
                        .find(|(_, session)| session.host == host.addr && session.client == src)
                        .map(|(token, _)| *token);
                    if existing.is_none() && self.sessions.len() >= 4096 {
                        send(
                            src,
                            Message::ConnectErr {
                                reason: "server busy".into(),
                            },
                        );
                        return out;
                    }
                    let token = existing.unwrap_or_else(|| loop {
                        let n = OsRng.next_u64();
                        if n != 0 && !self.sessions.contains_key(&n) {
                            break n;
                        }
                    });
                    self.sessions.insert(
                        token,
                        Session {
                            host: host.addr,
                            client: src,
                            seen: now,
                        },
                    );
                    println!(
                        "[rendezvous] matched {host_id} active_sessions={}",
                        self.sessions.len()
                    );
                    send(
                        host.addr,
                        Message::MatchReady {
                            relay_token: token,
                            peer_public_addr: src,
                            peer_lan_addrs: lan_addrs,
                        },
                    );
                    send(
                        src,
                        Message::MatchReady {
                            relay_token: token,
                            peer_public_addr: host.addr,
                            peer_lan_addrs: host.lan.clone(),
                        },
                    );
                } else {
                    send(
                        src,
                        Message::ConnectErr {
                            reason: format!("Host {host_id} no conectado al VPS."),
                        },
                    )
                }
            }
            _ => {}
        }
        out
    }
}
fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let option = |name: &str| {
        args.windows(2)
            .find(|p| p[0] == name)
            .map(|p| p[1].as_str())
    };
    let socket = UdpSocket::bind(option("--bind").unwrap_or("0.0.0.0:38810"))?;
    let sock = socket2::SockRef::from(&socket);
    sock.set_recv_buffer_size(8 * 1024 * 1024)?;
    sock.set_send_buffer_size(8 * 1024 * 1024)?;
    socket.set_read_timeout(Some(Duration::from_secs(1)))?;
    let mut server = Server::new(option("--secret").unwrap_or("").into());
    println!("[rendezvous] listening {}", socket.local_addr()?);
    let mut buf = [0; 2048];
    loop {
        match socket.recv_from(&mut buf) {
            Ok((len, src)) => {
                for (dest, packet) in server.process(src, &buf[..len], Instant::now()) {
                    let _ = socket.send_to(&packet, dest);
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::ConnectionReset
                ) =>
            {
                server.expire(Instant::now())
            }
            Err(e) => return Err(e),
        }
    }
}
#[cfg(test)]
#[test]
fn register_match_relay() {
    let mut s = Server::new("secret".into());
    let host = "127.0.0.1:10000".parse().unwrap();
    let client = "127.0.0.1:10001".parse().unwrap();
    let now = Instant::now();
    let reg = |secret: &str| {
        Message::RegisterHost {
            host_id: "pc".into(),
            vps_secret: secret.into(),
            lan_addrs: vec![host],
        }
        .encode()
        .unwrap()
    };
    let out = s.process(host, &reg("bad"), now);
    assert!(matches!(
        Message::decode(&out[0].1).unwrap(),
        Message::RegisterAck { ok: false, .. }
    ));
    let out = s.process(host, &reg("secret"), now);
    assert!(
        matches!(Message::decode(&out[0].1).unwrap(),Message::RegisterAck{ok:true,public_addr,..}if public_addr==host)
    );
    let req = Message::ConnectReq {
        host_id: "pc".into(),
        vps_secret: "secret".into(),
        lan_addrs: vec![client],
    }
    .encode()
    .unwrap();
    let out = s.process(client, &req, now);
    assert_eq!(out.len(), 2);
    let Message::MatchReady { relay_token, .. } = Message::decode(&out[1].1).unwrap() else {
        panic!()
    };
    let p = vikingo_proto::crypto::relay_wrap(relay_token, b"VKE1encrypted");
    assert_eq!(s.process(client, &p, now), vec![(host, p)]);
}

#[cfg(test)]
#[test]
fn relay_same_ip_port_migration_and_bad_secret() {
    let host = "127.0.0.1:10000".parse().unwrap();
    let client = "127.0.0.1:10001".parse().unwrap();
    let migrated = "127.0.0.1:10002".parse().unwrap();
    let mut server = Server::new("secret".into());
    let now = Instant::now();
    let bad = Message::ConnectReq {
        host_id: "pc".into(),
        vps_secret: "wrong".into(),
        lan_addrs: vec![],
    }
    .encode()
    .unwrap();
    assert!(matches!(
        Message::decode(&server.process(client, &bad, now)[0].1).unwrap(),
        Message::ConnectErr { .. }
    ));
    server.sessions.insert(
        42,
        Session {
            host,
            client,
            seen: now,
        },
    );
    let mut data = vec![0; 36];
    data[..4].copy_from_slice(b"VKE1");
    data[19] = 0x80;
    let packet = vikingo_proto::crypto::relay_wrap(42, &data);
    assert_eq!(server.process(migrated, &packet, now), vec![(host, packet)]);
    assert_eq!(server.sessions[&42].client, migrated);
    data[19] = 0;
    let reply = vikingo_proto::crypto::relay_wrap(42, &data);
    assert_eq!(server.process(host, &reply, now), vec![(migrated, reply)]);
}
