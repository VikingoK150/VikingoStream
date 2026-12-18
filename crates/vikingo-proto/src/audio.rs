use crate::{UdpHeader, UdpKind, UDP_HEADER_LEN};
pub const PCM_BYTES: usize = 960;
pub fn packet(
    seq: u32,
    timestamp_us: u64,
    pcm: &[u8; PCM_BYTES],
) -> [u8; UDP_HEADER_LEN + PCM_BYTES] {
    let mut data = [0; UDP_HEADER_LEN + PCM_BYTES];
    UdpHeader {
        kind: UdpKind::AudioPcm,
        flags: 0,
        chunk_idx: 0,
        chunk_count: 1,
        seq_or_frame: seq,
        timestamp_us,
    }
    .encode(&mut data)
    .unwrap();
    data[UDP_HEADER_LEN..].copy_from_slice(pcm);
    data
}
pub fn unpack(data: &[u8]) -> Option<(u32, &[u8; PCM_BYTES])> {
    let header = UdpHeader::decode(data).ok()?;
    if header.kind != UdpKind::AudioPcm || header.chunk_idx != 0 || header.chunk_count != 1 {
        return None;
    }
    Some((
        header.seq_or_frame,
        data.get(UDP_HEADER_LEN..)?.try_into().ok()?,
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pcm_roundtrip() {
        let pcm = [42; PCM_BYTES];
        let bytes = packet(7, 120, &pcm);
        assert_eq!(unpack(&bytes), Some((7, &pcm)));
        assert!(unpack(&bytes[..100]).is_none());
    }
}
