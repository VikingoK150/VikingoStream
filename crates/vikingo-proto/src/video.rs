use crate::{UdpHeader, UdpKind, FLAG_KEYFRAME, MAX_UDP_PAYLOAD, UDP_HEADER_LEN};

#[derive(Default)]
pub struct AnnexBSplitter {
    buffer: Vec<u8>,
}
impl AnnexBSplitter {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<(Vec<u8>, bool)> {
        self.buffer.extend_from_slice(bytes);
        let mut out = Vec::new();
        loop {
            let auds = nal_positions(&self.buffer)
                .into_iter()
                .filter(|&(_, n)| n == 9)
                .map(|(i, _)| i)
                .collect::<Vec<_>>();
            if auds.len() < 2 {
                break;
            }
            let end = auds[1];
            let frame: Vec<u8> = self.buffer.drain(..end).collect();
            let key = nal_positions(&frame).iter().any(|&(_, n)| n == 5 || n == 7);
            out.push((frame, key));
        }
        out
    }
    pub fn finish(&mut self) -> Option<(Vec<u8>, bool)> {
        if self.buffer.is_empty() {
            return None;
        }
        let frame = std::mem::take(&mut self.buffer);
        let key = nal_positions(&frame).iter().any(|&(_, n)| n == 5 || n == 7);
        Some((frame, key))
    }
}
fn nal_positions(data: &[u8]) -> Vec<(usize, u8)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 < data.len() {
        let prefix = if data[i..].starts_with(&[0, 0, 0, 1]) {
            4
        } else if data[i..].starts_with(&[0, 0, 1]) {
            3
        } else {
            i += 1;
            continue;
        };
        if i + prefix < data.len() {
            out.push((i, data[i + prefix] & 31));
        }
        i += prefix;
    }
    out
}
pub fn has_nal(data: &[u8], codec: u8, ty: u8) -> bool {
    data.windows(4).any(|w| {
        w[..3] == [0, 0, 1]
            && if codec == 1 {
                (w[3] >> 1) & 63 == ty
            } else {
                w[3] & 31 == ty
            }
    })
}
pub fn is_keyframe(data: &[u8], codec: u8) -> bool {
    if codec == 1 {
        [19, 20, 21, 32, 33, 34]
            .iter()
            .any(|&ty| has_nal(data, codec, ty))
    } else {
        has_nal(data, codec, 5) || has_nal(data, codec, 7)
    }
}
pub fn split_frame_to_chunks(
    frame_id: u32,
    timestamp_us: u64,
    is_keyframe: bool,
    data: &[u8],
) -> Vec<Vec<u8>> {
    let count = data.len().div_ceil(MAX_UDP_PAYLOAD);
    assert!(count <= u16::MAX as usize);
    data.chunks(MAX_UDP_PAYLOAD)
        .enumerate()
        .map(|(i, chunk)| {
            let mut packet = vec![0; UDP_HEADER_LEN + chunk.len()];
            UdpHeader {
                kind: UdpKind::VideoChunk,
                flags: if is_keyframe { FLAG_KEYFRAME } else { 0 },
                chunk_idx: i as u16,
                chunk_count: count as u16,
                seq_or_frame: frame_id,
                timestamp_us,
            }
            .encode(&mut packet)
            .unwrap();
            packet[UDP_HEADER_LEN..].copy_from_slice(chunk);
            packet
        })
        .collect()
}
struct Pending {
    header: UdpHeader,
    chunks: Vec<Option<Vec<u8>>>,
    received: usize,
}
#[derive(Debug, PartialEq, Eq)]
pub struct CompletedFrame {
    pub id: u32,
    pub data: Vec<u8>,
    pub key: bool,
}
#[derive(Default)]
pub struct FrameReassembler {
    pending: Vec<Pending>,
    next: Option<u32>,
    pub frames_completed: u64,
    pub frames_dropped: u64,
    pub chunks_lost: u64,
}
impl FrameReassembler {
    // Drain frames in decode order; a newer complete frame waits for its predecessor.
    pub fn push(&mut self, packet: &[u8]) -> Vec<CompletedFrame> {
        let mut ready = Vec::new();
        let Ok(h) = UdpHeader::decode(packet) else {
            return ready;
        };
        if h.kind != UdpKind::VideoChunk
            || h.chunk_count == 0
            || h.chunk_idx >= h.chunk_count
            || packet.len() > UDP_HEADER_LEN + MAX_UDP_PAYLOAD
        {
            return ready;
        }
        let mut next = *self.next.get_or_insert(h.seq_or_frame);
        let distance = h.seq_or_frame.wrapping_sub(next) as i32;
        if distance < 0 {
            return ready;
        }
        // Keep only the two most recent sequence positions. Retire a large jump in
        // constant time instead of iterating across every missing frame ID.
        if distance >= 2 {
            let retire = distance as u32 - 1;
            let mut known = 0u32;
            for p in std::mem::take(&mut self.pending) {
                if p.header.seq_or_frame.wrapping_sub(next) < retire {
                    known += 1;
                    if p.received == p.chunks.len() {
                        self.emit(p, &mut ready);
                    } else {
                        self.frames_dropped += 1;
                        self.chunks_lost += (p.chunks.len() - p.received) as u64;
                    }
                } else {
                    self.pending.push(p);
                }
            }
            self.frames_dropped += (retire - known) as u64;
            next = next.wrapping_add(retire);
        }
        if !self
            .pending
            .iter()
            .any(|p| p.header.seq_or_frame == h.seq_or_frame)
        {
            self.pending.push(Pending {
                header: h,
                chunks: vec![None; h.chunk_count as usize],
                received: 0,
            });
            self.pending
                .sort_by_key(|p| p.header.seq_or_frame.wrapping_sub(next));
        }
        let p = self
            .pending
            .iter_mut()
            .find(|p| p.header.seq_or_frame == h.seq_or_frame)
            .unwrap();
        if p.header.chunk_count == h.chunk_count
            && p.header.flags == h.flags
            && p.header.timestamp_us == h.timestamp_us
        {
            let slot = &mut p.chunks[h.chunk_idx as usize];
            if slot.is_none() {
                *slot = Some(packet[UDP_HEADER_LEN..].to_vec());
                p.received += 1;
            }
        }
        while self
            .pending
            .first()
            .is_some_and(|p| p.header.seq_or_frame == next && p.received == p.chunks.len())
        {
            let p = self.pending.remove(0);
            self.emit(p, &mut ready);
            next = next.wrapping_add(1);
        }
        self.next = Some(next);
        ready
    }
    fn emit(&mut self, p: Pending, ready: &mut Vec<CompletedFrame>) {
        self.frames_completed += 1;
        ready.push(CompletedFrame {
            id: p.header.seq_or_frame,
            data: p.chunks.into_iter().flatten().flatten().collect(),
            key: p.header.flags & FLAG_KEYFRAME != 0,
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splitter() {
        let data = [
            0, 0, 0, 1, 9, 0, 0, 1, 7, 42, 0, 0, 1, 8, 42, 0, 0, 1, 5, 42, 0, 0, 1, 9, 0, 0, 1, 1,
            42,
        ];
        let mut s = AnnexBSplitter::default();
        let mut out = Vec::new();
        for b in data {
            out.extend(s.push(&[b]));
        }
        out.push(s.finish().unwrap());
        assert_eq!(out.len(), 2);
        assert!(out[0].1);
        assert!(!out[1].1);
    }
    #[test]
    fn reassembly() {
        let data = vec![42; 2500];
        let packets = split_frame_to_chunks(1, 5, true, &data);
        let mut r = FrameReassembler::default();
        assert!(r.push(&packets[1]).is_empty());
        assert!(r.push(&packets[0]).is_empty());
        assert_eq!(
            r.push(&packets[2]),
            vec![CompletedFrame {
                id: 1,
                data: data.clone(),
                key: true
            }]
        );
        let packets = split_frame_to_chunks(2, 6, false, &data);
        assert!(r.push(&packets[0]).is_empty());
        let next = split_frame_to_chunks(3, 7, false, &[1]);
        assert!(r.push(&next[0]).is_empty());
        let next = split_frame_to_chunks(4, 8, false, &[2]);
        assert_eq!(
            r.push(&next[0]).iter().map(|f| f.id).collect::<Vec<_>>(),
            vec![3, 4]
        );
        assert_eq!(r.frames_dropped, 1);
        assert_eq!(r.chunks_lost, 2);
    }
    #[test]
    fn reordering_across_frames() {
        let mut r = FrameReassembler::default();
        let a = split_frame_to_chunks(20, 5, true, &vec![3; 2401]);
        let b = split_frame_to_chunks(21, 6, false, &[7]);
        assert!(r.push(&a[0]).is_empty());
        assert!(r.push(&b[0]).is_empty());
        assert!(r.push(&a[2]).is_empty());
        let ready = r.push(&a[1]);
        assert_eq!(ready.iter().map(|f| f.id).collect::<Vec<_>>(), vec![20, 21]);
        assert_eq!(r.frames_dropped, 0);
        assert_eq!(r.chunks_lost, 0);
    }
}

#[test]
fn codec_keyframes() {
    assert!(is_keyframe(&[0, 0, 1, 0x65], 0));
    assert!(!is_keyframe(&[0, 0, 1, 0x61], 0));
    for ty in [19, 20, 21, 32, 33, 34] {
        assert!(is_keyframe(&[0, 0, 0, 1, ty << 1, 1], 1));
    }
    assert!(!is_keyframe(&[0, 0, 1, 2, 1], 1));
}
