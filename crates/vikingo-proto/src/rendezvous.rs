use serde::{Deserialize, Serialize};
use std::{io, net::SocketAddr};
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Message {
    RegisterHost {
        host_id: String,
        vps_secret: String,
        lan_addrs: Vec<SocketAddr>,
    },
    RegisterAck {
        ok: bool,
        public_addr: SocketAddr,
        reason: String,
    },
    ConnectReq {
        host_id: String,
        vps_secret: String,
        lan_addrs: Vec<SocketAddr>,
    },
    ConnectErr {
        reason: String,
    },
    MatchReady {
        relay_token: u64,
        peer_public_addr: SocketAddr,
        peer_lan_addrs: Vec<SocketAddr>,
    },
}
impl Message {
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let mut bytes = b"VKRD".to_vec();
        bytes.extend(serde_json::to_vec(self).map_err(io::Error::other)?);
        if bytes.len() > 1200 {
            return Err(io::Error::other("rendezvous packet too large"));
        }
        Ok(bytes)
    }
    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() > 1200 || !bytes.starts_with(b"VKRD") {
            return Err(io::Error::other("invalid rendezvous packet"));
        }
        serde_json::from_slice(&bytes[4..]).map_err(io::Error::other)
    }
}
#[cfg(test)]
#[test]
fn roundtrip() {
    let addr = "127.0.0.1:38810".parse().unwrap();
    let msgs = [
        Message::RegisterHost {
            host_id: "pc".into(),
            vps_secret: "s".into(),
            lan_addrs: vec![addr],
        },
        Message::RegisterAck {
            ok: true,
            public_addr: addr,
            reason: String::new(),
        },
        Message::ConnectReq {
            host_id: "pc".into(),
            vps_secret: "s".into(),
            lan_addrs: vec![],
        },
        Message::ConnectErr {
            reason: "no".into(),
        },
        Message::MatchReady {
            relay_token: 42,
            peer_public_addr: addr,
            peer_lan_addrs: vec![addr],
        },
    ];
    for msg in msgs {
        assert_eq!(Message::decode(&msg.encode().unwrap()).unwrap(), msg)
    }
}
