use crate::{ControlMsg, UdpHeader, UdpKind, MAX_CLIPBOARD_BYTES, MAX_UDP_PAYLOAD, UDP_HEADER_LEN};
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    time::{Duration, Instant},
};
const WINDOW: u32 = 16;
const MAX_CHUNKS: usize = (MAX_CLIPBOARD_BYTES + 5).div_ceil(MAX_UDP_PAYLOAD);
fn header(kind: UdpKind, seq: u32, index: u16, count: u16) -> Vec<u8> {
    let mut packet = vec![0; UDP_HEADER_LEN];
    UdpHeader {
        kind,
        flags: 0,
        chunk_idx: index,
        chunk_count: count,
        seq_or_frame: seq,
        timestamp_us: 0,
    }
    .encode(&mut packet)
    .unwrap();
    packet
}
struct Pending {
    packets: Vec<Vec<u8>>,
    last: Option<Instant>,
}
#[derive(Default)]
pub struct Reliable {
    next: u32,
    expected: u32,
    send: BTreeMap<u32, Pending>,
    waiting: VecDeque<Vec<u8>>,
    receive: BTreeMap<u32, Vec<Option<Vec<u8>>>>,
}
impl Reliable {
    pub fn enqueue(&mut self, msg: &ControlMsg) -> io::Result<()> {
        if self.waiting.len() >= 256 {
            return Err(io::Error::other("reliable control backlog"));
        }
        let mut bytes = Vec::new();
        msg.write_to(&mut bytes)?;
        self.waiting.push_back(bytes);
        Ok(())
    }
    pub fn poll(&mut self, now: Instant) -> Vec<Vec<u8>> {
        while self.send.len() < WINDOW as usize {
            let Some(bytes) = self.waiting.pop_front() else {
                break;
            };
            let seq = self.next;
            self.next = self.next.wrapping_add(1);
            let count = bytes.len().div_ceil(MAX_UDP_PAYLOAD) as u16;
            let packets = bytes
                .chunks(MAX_UDP_PAYLOAD)
                .enumerate()
                .map(|(i, chunk)| {
                    let mut p = header(UdpKind::ControlReliable, seq, i as u16, count);
                    p.extend(chunk);
                    p
                })
                .collect();
            self.send.insert(
                seq,
                Pending {
                    packets,
                    last: None,
                },
            );
        }
        let mut out = Vec::new();
        for pending in self.send.values_mut() {
            if pending
                .last
                .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(40))
            {
                pending.last = Some(now);
                out.extend(pending.packets.iter().cloned())
            }
        }
        out
    }
    pub fn receive(&mut self, packet: &[u8]) -> io::Result<(Vec<Vec<u8>>, Vec<ControlMsg>)> {
        let h = UdpHeader::decode(packet)?;
        let seq = h.seq_or_frame;
        if h.kind == UdpKind::ControlAck {
            self.send.remove(&seq);
            return Ok((vec![], vec![]));
        }
        if h.kind != UdpKind::ControlReliable
            || h.chunk_count == 0
            || h.chunk_count as usize > MAX_CHUNKS
            || h.chunk_idx >= h.chunk_count
            || packet.len() > UDP_HEADER_LEN + MAX_UDP_PAYLOAD
        {
            return Err(io::Error::other("invalid reliable control"));
        }
        let delta = seq.wrapping_sub(self.expected);
        if delta >= 0x8000_0000 {
            return Ok((vec![header(UdpKind::ControlAck, seq, 0, 1)], vec![]));
        }
        if delta >= WINDOW {
            return Ok((vec![], vec![]));
        }
        let chunks = self
            .receive
            .entry(seq)
            .or_insert_with(|| vec![None; h.chunk_count as usize]);
        if chunks.len() != h.chunk_count as usize {
            return Err(io::Error::other("inconsistent fragment count"));
        }
        chunks[h.chunk_idx as usize] = Some(packet[UDP_HEADER_LEN..].to_vec());
        let mut acks = vec![];
        let mut messages = vec![];
        // ACK only after complete, ordered delivery, so the sender's window cannot outrun the receiver.
        while self
            .receive
            .get(&self.expected)
            .is_some_and(|c| c.iter().all(Option::is_some))
        {
            let chunks = self.receive.remove(&self.expected).unwrap();
            let bytes: Vec<u8> = chunks.into_iter().flatten().flatten().collect();
            messages.push(ControlMsg::read_from(&mut bytes.as_slice())?);
            acks.push(header(UdpKind::ControlAck, self.expected, 0, 1));
            self.expected = self.expected.wrapping_add(1);
        }
        Ok((acks, messages))
    }
}
#[cfg(test)]
#[test]
fn loss_retransmit_dedup_clipboard() {
    let mut a = Reliable::default();
    let mut b = Reliable::default();
    let msg = ControlMsg::ClipboardText {
        text: "x".repeat(MAX_CLIPBOARD_BYTES),
    };
    a.enqueue(&msg).unwrap();
    let now = Instant::now();
    let packets = a.poll(now);
    assert!(packets.len() > 1);
    for p in &packets[1..] {
        assert!(b.receive(p).unwrap().1.is_empty())
    }
    let retry = a.poll(now + Duration::from_millis(41));
    let mut delivered = vec![];
    for p in retry {
        let (acks, msgs) = b.receive(&p).unwrap();
        delivered.extend(msgs);
        for ack in acks {
            a.receive(&ack).unwrap();
        }
    }
    assert_eq!(delivered, vec![msg]);
    assert!(b.receive(&packets[0]).unwrap().1.is_empty());
    assert!(a.poll(now + Duration::from_millis(100)).is_empty());
}
