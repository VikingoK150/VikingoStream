use chacha20poly1305::{
    aead::{Aead, Payload},
    ChaCha20Poly1305, KeyInit, Nonce,
};
use hkdf::Hkdf;
use rand::{rngs::OsRng, RngCore};
use sha2::{Digest, Sha256};
use std::io;
use x25519_dalek::{PublicKey, StaticSecret};

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "E2E authentication failed")
}
pub struct E2eKeypair {
    pub secret: StaticSecret,
    pub public: [u8; 32],
    pub nonce: [u8; 16],
}
impl E2eKeypair {
    pub fn new() -> Self {
        let secret = StaticSecret::random_from_rng(OsRng);
        let public = PublicKey::from(&secret).to_bytes();
        let mut nonce = [0; 16];
        OsRng.fill_bytes(&mut nonce);
        Self {
            secret,
            public,
            nonce,
        }
    }
}
pub struct CipherState {
    tx: ChaCha20Poly1305,
    rx: ChaCha20Poly1305,
    pub session_id: u64,
    direction: u32,
    next: u64,
    highest: Option<u64>,
    window: u64,
}
pub fn derive_session_keys(
    secret: &StaticSecret,
    peer: [u8; 32],
    token: &str,
    host_nonce: [u8; 16],
    client_nonce: [u8; 16],
    is_host: bool,
) -> io::Result<CipherState> {
    let shared = secret.diffie_hellman(&PublicKey::from(peer));
    if !shared.was_contributory() {
        return Err(invalid());
    }
    let mut hash = Sha256::new();
    hash.update(b"vikingo-e2e-v1");
    hash.update(token.as_bytes());
    hash.update(host_nonce);
    hash.update(client_nonce);
    let salt = hash.finalize();
    let mut keys = [0; 72];
    Hkdf::<Sha256>::new(Some(&salt), shared.as_bytes())
        .expand(b"vikingo-session-keys-v1", &mut keys)
        .map_err(|_| invalid())?;
    let (tx, rx, dir) = if is_host {
        (&keys[..32], &keys[32..64], 0)
    } else {
        (&keys[32..64], &keys[..32], 1)
    };
    Ok(CipherState {
        tx: ChaCha20Poly1305::new_from_slice(tx).map_err(|_| invalid())?,
        rx: ChaCha20Poly1305::new_from_slice(rx).map_err(|_| invalid())?,
        session_id: u64::from_le_bytes(keys[64..72].try_into().unwrap()),
        direction: dir,
        next: 0,
        highest: None,
        window: 0,
    })
}
fn nonce(dir: u32, n: u64) -> [u8; 12] {
    let mut out = [0; 12];
    out[..4].copy_from_slice(&dir.to_le_bytes());
    out[4..].copy_from_slice(&n.to_le_bytes());
    out
}
impl CipherState {
    pub fn seal(&mut self, plain: &[u8]) -> io::Result<Vec<u8>> {
        // Reserve the high bit for the sender role, allowing a blind relay to
        // route a port migration when both peers share a public IP.
        if self.next >= (1u64 << 63) {
            return Err(invalid());
        }
        let n = self.next | ((self.direction as u64) << 63);
        self.next = self.next.checked_add(1).ok_or_else(invalid)?;
        let mut out = b"VKE1".to_vec();
        out.extend(self.session_id.to_le_bytes());
        out.extend(n.to_le_bytes());
        let encrypted = self
            .tx
            .encrypt(
                Nonce::from_slice(&nonce(self.direction, n)),
                Payload {
                    msg: plain,
                    aad: &out,
                },
            )
            .map_err(|_| invalid())?;
        out.extend(encrypted);
        Ok(out)
    }
    pub fn open(&mut self, packet: &[u8]) -> io::Result<Vec<u8>> {
        if packet.len() < 36
            || &packet[..4] != b"VKE1"
            || packet[4..12] != self.session_id.to_le_bytes()
        {
            return Err(invalid());
        }
        let n = u64::from_le_bytes(packet[12..20].try_into().unwrap());
        if (n >> 63) as u32 != 1 - self.direction {
            return Err(invalid());
        }
        if let Some(high) = self.highest {
            if n <= high {
                let d = high - n;
                if d >= 64 || self.window & (1 << d) != 0 {
                    return Err(invalid());
                }
            }
        }
        let plain = self
            .rx
            .decrypt(
                Nonce::from_slice(&nonce(1 - self.direction, n)),
                Payload {
                    msg: &packet[20..],
                    aad: &packet[..20],
                },
            )
            .map_err(|_| invalid())?;
        match self.highest {
            None => {
                self.highest = Some(n);
                self.window = 1
            }
            Some(high) if n > high => {
                self.window = if n - high >= 64 {
                    1
                } else {
                    (self.window << (n - high)) | 1
                };
                self.highest = Some(n)
            }
            Some(high) => self.window |= 1 << (high - n),
        }
        Ok(plain)
    }
}
pub fn relay_wrap(token: u64, packet: &[u8]) -> Vec<u8> {
    let mut out = b"VKR1".to_vec();
    out.extend(token.to_le_bytes());
    out.extend(packet);
    out
}
pub fn relay_unwrap(packet: &[u8]) -> Option<(u64, &[u8])> {
    if packet.len() < 16 || &packet[..4] != b"VKR1" {
        return None;
    }
    Some((
        u64::from_le_bytes(packet[4..12].try_into().ok()?),
        &packet[12..],
    ))
}
#[cfg(test)]
#[test]
fn authenticated_roundtrip() {
    let h = E2eKeypair::new();
    let c = E2eKeypair::new();
    let mut tx = derive_session_keys(&h.secret, c.public, "token", h.nonce, c.nonce, true).unwrap();
    let mut rx =
        derive_session_keys(&c.secret, h.public, "token", h.nonce, c.nonce, false).unwrap();
    let mut wrong =
        derive_session_keys(&c.secret, h.public, "wrong", h.nonce, c.nonce, false).unwrap();
    let packet = tx.seal(b"hello").unwrap();
    assert!(wrong.open(&packet).is_err());
    let mut tamper = packet.clone();
    *tamper.last_mut().unwrap() ^= 1;
    assert!(rx.open(&tamper).is_err());
    assert_eq!(rx.open(&packet).unwrap(), b"hello");
    assert!(rx.open(&packet).is_err());
    let old = tx.seal(b"old").unwrap();
    for _ in 0..65 {
        rx.open(&tx.seal(b"x").unwrap()).unwrap();
    }
    assert!(rx.open(&old).is_err());
    assert_eq!(tx.open(&rx.seal(b"reply").unwrap()).unwrap(), b"reply");
    let wrap = relay_wrap(123, &packet);
    assert_eq!(relay_unwrap(&wrap), Some((123, packet.as_slice())));
}
