#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputState {
    Gamepad(Gamepad),
    MouseAbs { x_norm: u16, y_norm: u16 },
    MouseRel { dx: i16, dy: i16 },
    MouseBtn { button: u8, pressed: bool },
    MouseWheel { dx: i16, dy: i16 },
}
impl InputState {
    pub fn encode(self) -> Vec<u8> {
        let (tag, a, b) = match self {
            Self::Gamepad(gamepad) => return gamepad.encode(),
            Self::MouseAbs { x_norm, y_norm } => (1, x_norm, y_norm),
            Self::MouseRel { dx, dy } => (2, dx as u16, dy as u16),
            Self::MouseBtn { button, pressed } => return vec![3, button, u8::from(pressed)],
            Self::MouseWheel { dx, dy } => (4, dx as u16, dy as u16),
        };
        let mut out = vec![tag];
        out.extend_from_slice(&a.to_le_bytes());
        out.extend_from_slice(&b.to_le_bytes());
        out
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.first() == Some(&5) {
            return Gamepad::decode(bytes).map(Self::Gamepad);
        }
        if bytes.len() == 3 && bytes[0] == 3 && bytes[1] < 5 && bytes[2] <= 1 {
            return Some(Self::MouseBtn {
                button: bytes[1],
                pressed: bytes[2] != 0,
            });
        }
        if bytes.len() != 5 {
            return None;
        }
        let a = u16::from_le_bytes([bytes[1], bytes[2]]);
        let b = u16::from_le_bytes([bytes[3], bytes[4]]);
        match bytes[0] {
            1 => Some(Self::MouseAbs {
                x_norm: a,
                y_norm: b,
            }),
            2 => Some(Self::MouseRel {
                dx: a as i16,
                dy: b as i16,
            }),
            4 => Some(Self::MouseWheel {
                dx: a as i16,
                dy: b as i16,
            }),
            _ => None,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mouse_roundtrip() {
        for msg in [
            InputState::MouseAbs {
                x_norm: 65535,
                y_norm: 0,
            },
            InputState::MouseRel { dx: -120, dy: 42 },
            InputState::MouseBtn {
                button: 4,
                pressed: true,
            },
            InputState::MouseWheel { dx: 120, dy: -120 },
        ] {
            assert_eq!(InputState::decode(&msg.encode()), Some(msg));
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gamepad {
    pub buttons: u16,
    pub lt: u8,
    pub rt: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}
impl Gamepad {
    pub fn encode(self) -> Vec<u8> {
        let mut bytes = vec![5];
        bytes.extend(self.buttons.to_le_bytes());
        bytes.extend([self.lt, self.rt]);
        for v in [self.lx, self.ly, self.rx, self.ry] {
            bytes.extend(v.to_le_bytes());
        }
        bytes
    }
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != 13 || bytes[0] != 5 {
            return None;
        }
        Some(Self {
            buttons: u16::from_le_bytes([bytes[1], bytes[2]]),
            lt: bytes[3],
            rt: bytes[4],
            lx: i16::from_le_bytes([bytes[5], bytes[6]]),
            ly: i16::from_le_bytes([bytes[7], bytes[8]]),
            rx: i16::from_le_bytes([bytes[9], bytes[10]]),
            ry: i16::from_le_bytes([bytes[11], bytes[12]]),
        })
    }
}
#[cfg(test)]
#[test]
fn gamepad_roundtrip() {
    let value = Gamepad {
        buttons: 0xa401,
        lt: 128,
        rt: 255,
        lx: -2048,
        ly: 32767,
        rx: -32768,
        ry: 12,
    };
    assert_eq!(
        InputState::decode(&value.encode()),
        Some(InputState::Gamepad(value))
    );
}
