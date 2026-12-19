use crate::{UdpHeader, UdpKind, UDP_HEADER_LEN};
pub const MIC_BYTES: usize = 480;
fn datagram(kind: UdpKind, seq: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0; UDP_HEADER_LEN];
    UdpHeader {
        kind,
        flags: 0,
        chunk_idx: 0,
        chunk_count: 1,
        seq_or_frame: seq,
        timestamp_us: 0,
    }
    .encode(&mut out)
    .unwrap();
    out.extend_from_slice(payload);
    out
}
pub fn mic_packet(seq: u32, pcm: &[u8; MIC_BYTES]) -> Vec<u8> {
    datagram(UdpKind::MicPcm, seq, pcm)
}
pub fn mic_unpack(packet: &[u8]) -> Option<(u32, &[u8; MIC_BYTES])> {
    let h = UdpHeader::decode(packet).ok()?;
    if h.kind != UdpKind::MicPcm || h.chunk_count != 1 || h.chunk_idx != 0 {
        return None;
    }
    Some((
        h.seq_or_frame,
        packet.get(UDP_HEADER_LEN..)?.try_into().ok()?,
    ))
}
pub fn rumble_packet(seq: u32, large: u8, small: u8) -> Vec<u8> {
    datagram(UdpKind::GamepadRumble, seq, &[large, small])
}
pub fn rumble_unpack(packet: &[u8]) -> Option<(u8, u8)> {
    let h = UdpHeader::decode(packet).ok()?;
    if h.kind != UdpKind::GamepadRumble
        || h.chunk_count != 1
        || h.chunk_idx != 0
        || packet.len() != UDP_HEADER_LEN + 2
    {
        return None;
    }
    Some((packet[UDP_HEADER_LEN], packet[UDP_HEADER_LEN + 1]))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mic_roundtrip() {
        let pcm = [42; MIC_BYTES];
        assert_eq!(mic_unpack(&mic_packet(10, &pcm)), Some((10, &pcm)));
    }
    #[test]
    fn rumble_roundtrip() {
        assert_eq!(rumble_unpack(&rumble_packet(3, 240, 17)), Some((240, 17)));
    }
    #[test]
    fn clipboard_limit() {
        let msg = crate::ControlMsg::ClipboardText {
            text: "x".repeat(crate::MAX_CLIPBOARD_BYTES + 1),
        };
        assert!(msg.write_to(&mut Vec::new()).is_err());
    }
}

/// A fixed manual rate never changes. Adaptation uses successive one-second measurement intervals.
pub struct AdaptiveBitrate {
    enabled: bool,
    original: u8,
    floor: u8,
    current: u8,
    bad: u8,
    good: u8,
}
impl AdaptiveBitrate {
    pub fn new(enabled: bool, original: u8, floor: u8) -> Self {
        Self {
            enabled,
            original,
            floor: floor.max(1).min(original),
            current: original,
            bad: 0,
            good: 0,
        }
    }
    pub fn sample(&mut self, packets: u64, lost: u64) -> Option<u8> {
        if !self.enabled || packets == 0 {
            self.bad = 0;
            self.good = 0;
            return None;
        }
        let loss = 100.0 * lost as f64 / (packets + lost).max(1) as f64;
        if loss > 1.5 {
            self.bad = self.bad.saturating_add(1);
            self.good = 0;
        } else if lost == 0 {
            self.good = self.good.saturating_add(1);
            self.bad = 0;
        } else {
            self.bad = 0;
            self.good = 0;
        }
        let next = if self.bad >= 2 {
            self.bad = 0;
            self.current.saturating_sub(5).max(self.floor)
        } else if self.good >= 5 {
            self.good = 0;
            self.current.saturating_add(5).min(self.original)
        } else {
            self.current
        };
        if next != self.current {
            self.current = next;
            Some(next)
        } else {
            None
        }
    }
}
#[cfg(test)]
#[test]
fn adaptive_policy() {
    let mut fixed = AdaptiveBitrate::new(false, 35, 20);
    for _ in 0..10 {
        assert_eq!(fixed.sample(100, 30), None);
    }
    let mut adaptive = AdaptiveBitrate::new(true, 35, 23);
    assert_eq!(adaptive.sample(100, 2), None);
    assert_eq!(adaptive.sample(100, 2), Some(30));
    for expected in [25, 23] {
        assert_eq!(adaptive.sample(100, 2), None);
        assert_eq!(adaptive.sample(100, 2), Some(expected));
    }
    for _ in 0..4 {
        assert_eq!(adaptive.sample(100, 0), None);
    }
    assert_eq!(adaptive.sample(100, 0), Some(28));
}

pub fn network_quality(rtt_ms: f64, loss_pct: f64) -> &'static str {
    if rtt_ms < 25.0 && loss_pct < 0.5 {
        "BUENA"
    } else if rtt_ms < 60.0 && loss_pct < 2.0 {
        "MEDIA"
    } else {
        "DEBIL"
    }
}
#[test]
fn signal_boundaries() {
    assert_eq!(network_quality(24.9, 0.49), "BUENA");
    assert_eq!(network_quality(25.0, 0.5), "MEDIA");
    assert_eq!(network_quality(59.9, 1.99), "MEDIA");
    assert_eq!(network_quality(60.0, 0.0), "DEBIL");
    assert_eq!(network_quality(1.0, 2.0), "DEBIL");
}
