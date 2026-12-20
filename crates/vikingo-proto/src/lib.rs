use std::io::{self, Read, Write};

pub const FLAG_KEYFRAME: u8 = 0x01;

pub const DEFAULT_PORT: u16 = 38800;
pub const MAX_UDP_PAYLOAD: usize = 1140;
pub const UDP_MAGIC: [u8; 4] = *b"VKU1";
pub const UDP_HEADER_LEN: usize = 24;
pub const MAX_CLIPBOARD_BYTES: usize = 64 * 1024;

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UdpKind {
    Ping = 1,
    Pong = 2,
    LoadTest = 3,
    VideoChunk = 4,
    AudioPcm = 5,
    InputState = 6,
    MicPcm = 7,
    GamepadRumble = 8,
    ControlReliable = 9,
    ControlAck = 10,
    SessionProbe = 11,
}

impl UdpKind {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Ping),
            2 => Some(Self::Pong),
            3 => Some(Self::LoadTest),
            4 => Some(Self::VideoChunk),
            5 => Some(Self::AudioPcm),
            6 => Some(Self::InputState),
            7 => Some(Self::MicPcm),
            8 => Some(Self::GamepadRumble),
            9 => Some(Self::ControlReliable),
            10 => Some(Self::ControlAck),
            11 => Some(Self::SessionProbe),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UdpHeader {
    pub kind: UdpKind,
    pub flags: u8,
    pub chunk_idx: u16,
    pub chunk_count: u16,
    pub seq_or_frame: u32,
    pub timestamp_us: u64,
}

impl UdpHeader {
    pub fn encode(&self, buf: &mut [u8]) -> io::Result<()> {
        if buf.len() < UDP_HEADER_LEN {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "buffer too small",
            ));
        }
        buf[0..4].copy_from_slice(&UDP_MAGIC);
        buf[4] = self.kind as u8;
        buf[5] = self.flags;
        buf[6..8].copy_from_slice(&self.chunk_idx.to_le_bytes());
        buf[8..10].copy_from_slice(&self.chunk_count.to_le_bytes());
        buf[10..12].copy_from_slice(&0u16.to_le_bytes());
        buf[12..16].copy_from_slice(&self.seq_or_frame.to_le_bytes());
        buf[16..24].copy_from_slice(&self.timestamp_us.to_le_bytes());
        Ok(())
    }

    pub fn decode(buf: &[u8]) -> io::Result<Self> {
        if buf.len() < UDP_HEADER_LEN {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "udp packet too short",
            ));
        }
        if buf[0..4] != UDP_MAGIC {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid udp magic",
            ));
        }
        let kind = UdpKind::from_u8(buf[4])
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "unknown udp kind"))?;
        Ok(Self {
            kind,
            flags: buf[5],
            chunk_idx: u16::from_le_bytes([buf[6], buf[7]]),
            chunk_count: u16::from_le_bytes([buf[8], buf[9]]),
            seq_or_frame: u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]),
            timestamp_us: u64::from_le_bytes([
                buf[16], buf[17], buf[18], buf[19], buf[20], buf[21], buf[22], buf[23],
            ]),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlMsg {
    HandshakeReq {
        token: String,
        client_name: String,
    },
    HandshakeAck {
        accepted: bool,
        udp_port: u16,
        reason: String,
    },
    StartLoadTest {
        target_mbps: u32,
        duration_secs: u32,
    },
    LoadTestReport {
        received_packets: u64,
        received_bytes: u64,
    },
    StartVideo {
        width: u16,
        height: u16,
        fps: u8,
        bitrate_mbps: u8,
    },
    StartVideoCodec {
        width: u16,
        height: u16,
        fps: u8,
        bitrate_mbps: u8,
        codec: u8,
    },
    VideoCodec {
        codec: u8,
    },
    Kicked,
    AndroidAction {
        action: u8,
    },
    TextInput {
        text: String,
    },
    SwitchMonitor {
        index: u8,
    },
    MonitorInfo {
        current: u8,
        count: u8,
    },
    StopVideo,
    RequestKeyframe,
    StartAudio {
        sample_rate: u32,
        channels: u16,
        frame_ms: u16,
    },
    StopAudio,
    ClipboardText {
        text: String,
    },
    StartMic {
        sample_rate: u32,
        channels: u16,
        frame_ms: u16,
    },
    StopMic,
    SetBitrate {
        bitrate_mbps: u8,
    },
    CursorShape {
        kind: u8,
    },
    KeyEvent {
        scancode: u16,
        extended: bool,
        pressed: bool,
    },
}

impl ControlMsg {
    pub fn write_to<W: Write>(&self, w: &mut W) -> io::Result<()> {
        let mut payload = Vec::with_capacity(64);
        match self {
            Self::HandshakeReq { token, client_name } => {
                payload.push(1);
                write_str(&mut payload, token);
                write_str(&mut payload, client_name);
            }
            Self::HandshakeAck {
                accepted,
                udp_port,
                reason,
            } => {
                payload.push(2);
                payload.push(u8::from(*accepted));
                payload.extend_from_slice(&udp_port.to_le_bytes());
                write_str(&mut payload, reason);
            }
            Self::StartLoadTest {
                target_mbps,
                duration_secs,
            } => {
                payload.push(3);
                payload.extend_from_slice(&target_mbps.to_le_bytes());
                payload.extend_from_slice(&duration_secs.to_le_bytes());
            }
            Self::LoadTestReport {
                received_packets,
                received_bytes,
            } => {
                payload.push(4);
                payload.extend_from_slice(&received_packets.to_le_bytes());
                payload.extend_from_slice(&received_bytes.to_le_bytes());
            }
            Self::StartVideo {
                width,
                height,
                fps,
                bitrate_mbps,
            } => {
                payload.push(5);
                payload.extend_from_slice(&width.to_le_bytes());
                payload.extend_from_slice(&height.to_le_bytes());
                payload.extend_from_slice(&[*fps, *bitrate_mbps]);
            }
            Self::StartVideoCodec {
                width,
                height,
                fps,
                bitrate_mbps,
                codec,
            } => {
                payload.push(16);
                payload.extend_from_slice(&width.to_le_bytes());
                payload.extend_from_slice(&height.to_le_bytes());
                payload.extend_from_slice(&[*fps, *bitrate_mbps, *codec]);
            }
            Self::VideoCodec { codec } => payload.extend_from_slice(&[17, *codec]),
            Self::Kicked => payload.push(18),
            Self::AndroidAction { action } => payload.extend_from_slice(&[19, *action]),
            Self::TextInput { text } => {
                if text.len() > 1024 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "text input exceeds 1024 bytes",
                    ));
                }
                payload.push(20);
                payload.extend_from_slice(text.as_bytes());
            }
            Self::SwitchMonitor { index } => payload.extend_from_slice(&[21, *index]),
            Self::MonitorInfo { current, count } => {
                payload.extend_from_slice(&[22, *current, *count])
            }
            Self::StopVideo => payload.push(6),
            Self::RequestKeyframe => payload.push(7),
            Self::StartAudio {
                sample_rate,
                channels,
                frame_ms,
            } => {
                payload.push(8);
                payload.extend_from_slice(&sample_rate.to_le_bytes());
                payload.extend_from_slice(&channels.to_le_bytes());
                payload.extend_from_slice(&frame_ms.to_le_bytes());
            }
            Self::StopAudio => payload.push(9),
            Self::ClipboardText { text } => {
                if text.len() > MAX_CLIPBOARD_BYTES {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "clipboard text exceeds 64 KiB",
                    ));
                }
                payload.push(11);
                payload.extend_from_slice(text.as_bytes());
            }
            Self::StartMic {
                sample_rate,
                channels,
                frame_ms,
            } => {
                payload.push(12);
                payload.extend_from_slice(&sample_rate.to_le_bytes());
                payload.extend_from_slice(&channels.to_le_bytes());
                payload.extend_from_slice(&frame_ms.to_le_bytes());
            }
            Self::StopMic => payload.push(13),
            Self::CursorShape { kind } => {
                if *kind > 13 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "unknown cursor shape",
                    ));
                }
                payload.extend_from_slice(&[15, *kind]);
            }
            Self::SetBitrate { bitrate_mbps } => {
                payload.push(14);
                payload.push(*bitrate_mbps);
            }
            Self::KeyEvent {
                scancode,
                extended,
                pressed,
            } => {
                payload.push(10);
                payload.extend_from_slice(&scancode.to_le_bytes());
                payload.extend_from_slice(&[u8::from(*extended), u8::from(*pressed)]);
            }
        }
        let len = payload.len() as u32;
        w.write_all(&len.to_le_bytes())?;
        w.write_all(&payload)?;
        w.flush()
    }

    pub fn read_from<R: Read>(r: &mut R) -> io::Result<Self> {
        let mut len_buf = [0u8; 4];
        r.read_exact(&mut len_buf)?;
        let len = u32::from_le_bytes(len_buf) as usize;
        if len == 0 || len > MAX_CLIPBOARD_BYTES + 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid control msg length",
            ));
        }
        let mut buf = vec![0u8; len];
        r.read_exact(&mut buf)?;
        let tag = buf[0];
        let mut pos = 1;
        match tag {
            1 => {
                let token = read_str(&buf, &mut pos)?;
                let client_name = read_str(&buf, &mut pos)?;
                Ok(Self::HandshakeReq { token, client_name })
            }
            2 => {
                if pos + 3 > buf.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "truncated ack",
                    ));
                }
                let accepted = buf[pos] != 0;
                let udp_port = u16::from_le_bytes([buf[pos + 1], buf[pos + 2]]);
                pos += 3;
                let reason = read_str(&buf, &mut pos)?;
                Ok(Self::HandshakeAck {
                    accepted,
                    udp_port,
                    reason,
                })
            }
            3 => {
                if pos + 8 > buf.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "truncated load test",
                    ));
                }
                let target_mbps = u32::from_le_bytes(buf[pos..pos + 4].try_into().unwrap());
                let duration_secs = u32::from_le_bytes(buf[pos + 4..pos + 8].try_into().unwrap());
                Ok(Self::StartLoadTest {
                    target_mbps,
                    duration_secs,
                })
            }
            4 => {
                if pos + 16 > buf.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "truncated report",
                    ));
                }
                let received_packets = u64::from_le_bytes(buf[pos..pos + 8].try_into().unwrap());
                let received_bytes = u64::from_le_bytes(buf[pos + 8..pos + 16].try_into().unwrap());
                Ok(Self::LoadTestReport {
                    received_packets,
                    received_bytes,
                })
            }
            5 if buf.len() >= 7 => Ok(Self::StartVideo {
                width: u16::from_le_bytes([buf[1], buf[2]]),
                height: u16::from_le_bytes([buf[3], buf[4]]),
                fps: buf[5],
                bitrate_mbps: buf[6],
            }),
            5 => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated video request",
            )),
            16 if buf.len() == 8 && buf[7] <= 1 => Ok(Self::StartVideoCodec {
                width: u16::from_le_bytes([buf[1], buf[2]]),
                height: u16::from_le_bytes([buf[3], buf[4]]),
                fps: buf[5],
                bitrate_mbps: buf[6],
                codec: buf[7],
            }),
            17 if buf.len() == 2 && buf[1] <= 1 => Ok(Self::VideoCodec { codec: buf[1] }),
            18 if buf.len() == 1 => Ok(Self::Kicked),
            19 if buf.len() == 2 => Ok(Self::AndroidAction { action: buf[1] }),
            20 if buf.len() <= 1025 => Ok(Self::TextInput {
                text: String::from_utf8(buf[1..].to_vec()).map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "invalid text input UTF-8")
                })?,
            }),
            21 if buf.len() == 2 => Ok(Self::SwitchMonitor { index: buf[1] }),
            22 if buf.len() == 3 && buf[1] < buf[2] => Ok(Self::MonitorInfo {
                current: buf[1],
                count: buf[2],
            }),
            6 => Ok(Self::StopVideo),
            7 => Ok(Self::RequestKeyframe),
            8 if buf.len() == 9 => Ok(Self::StartAudio {
                sample_rate: u32::from_le_bytes(buf[1..5].try_into().unwrap()),
                channels: u16::from_le_bytes(buf[5..7].try_into().unwrap()),
                frame_ms: u16::from_le_bytes(buf[7..9].try_into().unwrap()),
            }),
            9 => Ok(Self::StopAudio),
            10 if buf.len() == 5 => Ok(Self::KeyEvent {
                scancode: u16::from_le_bytes([buf[1], buf[2]]),
                extended: buf[3] != 0,
                pressed: buf[4] != 0,
            }),
            11 => Ok(Self::ClipboardText {
                text: String::from_utf8(buf[1..].to_vec()).map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "invalid clipboard UTF-8")
                })?,
            }),
            12 if buf.len() == 9 => Ok(Self::StartMic {
                sample_rate: u32::from_le_bytes(buf[1..5].try_into().unwrap()),
                channels: u16::from_le_bytes(buf[5..7].try_into().unwrap()),
                frame_ms: u16::from_le_bytes(buf[7..9].try_into().unwrap()),
            }),
            13 if buf.len() == 1 => Ok(Self::StopMic),
            15 if buf.len() == 2 && buf[1] <= 13 => Ok(Self::CursorShape { kind: buf[1] }),
            14 if buf.len() == 2 && buf[1] > 0 => Ok(Self::SetBitrate {
                bitrate_mbps: buf[1],
            }),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unknown control tag",
            )),
        }
    }
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    out.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(bytes);
}

fn read_str(buf: &[u8], pos: &mut usize) -> io::Result<String> {
    if *pos + 2 > buf.len() {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "truncated str len",
        ));
    }
    let len = u16::from_le_bytes([buf[*pos], buf[*pos + 1]]) as usize;
    *pos += 2;
    if *pos + len > buf.len() {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "truncated str body",
        ));
    }
    let s = String::from_utf8(buf[*pos..*pos + len].to_vec())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid utf8"))?;
    *pos += len;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    #[ignore = "requires the Java ReverseInterop host"]
    fn android_host_java_interop() {
        use std::{net::TcpStream, time::Duration};
        let mut tcp = TcpStream::connect("127.0.0.1:39801").unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        ControlMsg::HandshakeReq {
            token: "android-test-token".into(),
            client_name: "Rust Android actions".into(),
        }
        .write_to(&mut tcp)
        .unwrap();
        assert_eq!(
            ControlMsg::read_from(&mut tcp).unwrap(),
            ControlMsg::HandshakeAck {
                accepted: true,
                udp_port: 39801,
                reason: "ok:android".into()
            }
        );
        for action in 1..=7 {
            ControlMsg::AndroidAction { action }
                .write_to(&mut tcp)
                .unwrap();
        }
    }
    #[test]
    fn android_action_roundtrip() {
        for action in 1..=11 {
            let msg = ControlMsg::AndroidAction { action };
            let mut bytes = Vec::new();
            msg.write_to(&mut bytes).unwrap();
            assert_eq!(bytes, [2, 0, 0, 0, 19, action]);
            assert_eq!(ControlMsg::read_from(&mut bytes.as_slice()).unwrap(), msg);
        }
    }
    #[test]
    fn text_input_roundtrip() {
        let msg = ControlMsg::TextInput {
            text: "hola ñáé @/:¡¿".into(),
        };
        let mut bytes = Vec::new();
        msg.write_to(&mut bytes).unwrap();
        assert_eq!(ControlMsg::read_from(&mut bytes.as_slice()).unwrap(), msg);
        let too_long = ControlMsg::TextInput {
            text: "a".repeat(1025),
        };
        assert!(too_long.write_to(&mut Vec::new()).is_err());
    }
    #[test]
    fn udp_header_roundtrip() {
        let hdr = UdpHeader {
            kind: UdpKind::VideoChunk,
            flags: 0x01,
            chunk_idx: 3,
            chunk_count: 12,
            seq_or_frame: 4242,
            timestamp_us: 9876543210,
        };
        let mut buf = [0u8; UDP_HEADER_LEN];
        hdr.encode(&mut buf).unwrap();
        let decoded = UdpHeader::decode(&buf).unwrap();
        assert_eq!(hdr, decoded);
    }

    #[test]
    fn control_msg_roundtrip() {
        let msgs = vec![
            ControlMsg::ClipboardText {
                text: "texto á".into(),
            },
            ControlMsg::ClipboardText {
                text: "x".repeat(MAX_CLIPBOARD_BYTES),
            },
            ControlMsg::StartMic {
                sample_rate: 48000,
                channels: 1,
                frame_ms: 5,
            },
            ControlMsg::StopMic,
            ControlMsg::SetBitrate { bitrate_mbps: 35 },
            ControlMsg::StartVideoCodec {
                width: 1280,
                height: 720,
                fps: 120,
                bitrate_mbps: 18,
                codec: 1,
            },
            ControlMsg::VideoCodec { codec: 0 },
            ControlMsg::Kicked,
            ControlMsg::CursorShape { kind: 3 },
            ControlMsg::StartVideo {
                width: 1920,
                height: 1080,
                fps: 60,
                bitrate_mbps: 20,
            },
            ControlMsg::SwitchMonitor { index: 255 },
            ControlMsg::MonitorInfo {
                current: 1,
                count: 2,
            },
            ControlMsg::StopVideo,
            ControlMsg::RequestKeyframe,
            ControlMsg::StartAudio {
                sample_rate: 48000,
                channels: 2,
                frame_ms: 5,
            },
            ControlMsg::StopAudio,
            ControlMsg::KeyEvent {
                scancode: 0x1d,
                extended: true,
                pressed: false,
            },
            ControlMsg::HandshakeReq {
                token: "vikingo-lan".into(),
                client_name: "laptop".into(),
            },
            ControlMsg::HandshakeAck {
                accepted: true,
                udp_port: 38800,
                reason: "ok".into(),
            },
            ControlMsg::StartLoadTest {
                target_mbps: 30,
                duration_secs: 10,
            },
            ControlMsg::LoadTestReport {
                received_packets: 25000,
                received_bytes: 30_000_000,
            },
        ];
        for msg in msgs {
            let mut buf = Vec::new();
            msg.write_to(&mut buf).unwrap();
            let mut cur = Cursor::new(buf);
            let decoded = ControlMsg::read_from(&mut cur).unwrap();
            assert_eq!(msg, decoded);
        }
    }
}

pub mod video;

pub mod audio;

pub mod input;
pub mod settings;

pub mod v11;

#[cfg(test)]
#[test]
fn cursor_shape_roundtrip() {
    for kind in 0..=13 {
        let msg = ControlMsg::CursorShape { kind };
        let mut bytes = Vec::new();
        msg.write_to(&mut bytes).unwrap();
        assert_eq!(ControlMsg::read_from(&mut bytes.as_slice()).unwrap(), msg);
    }
    assert!(ControlMsg::CursorShape { kind: 14 }
        .write_to(&mut Vec::new())
        .is_err());
}

pub mod crypto;
pub mod profile;
pub mod reliable;
pub mod remote;
pub mod rendezvous;
