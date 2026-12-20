use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex},
};
static KEYS: LazyLock<Mutex<HashMap<(u16, bool), usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static BUTTONS: LazyLock<Mutex<HashMap<u8, usize>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
use vikingo_proto::input::InputState;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
#[derive(Default)]
pub struct Injector {
    keys: HashSet<(u16, bool)>,
    buttons: HashSet<u8>,
    monitor: Option<windows::Win32::Foundation::RECT>,
}
impl Injector {
    pub fn new() -> Self {
        let mut injector = Self::default();
        injector.monitor = crate::video_native::selected_rect();
        injector
    }
    pub fn update_monitor(&mut self) {
        self.monitor = crate::video_native::selected_rect();
    }
    pub fn key(&mut self, scan: u16, extended: bool, pressed: bool) {
        let key = (scan, extended);
        let mut keys = KEYS.lock().unwrap();
        if pressed {
            if self.keys.insert(key) {
                let count = keys.entry(key).or_default();
                *count += 1;
                if *count > 1 {
                    return;
                }
            }
        } else if self.keys.remove(&key) {
            if let Some(count) = keys.get_mut(&key) {
                *count -= 1;
                if *count > 0 {
                    return;
                }
                keys.remove(&key);
            }
        } else {
            return;
        }
        let mut flags = KEYEVENTF_SCANCODE;
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !pressed {
            flags |= KEYEVENTF_KEYUP;
        }
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wScan: scan,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        unsafe {
            let _ = SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        }
    }
    fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: u32) {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: data,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
    }
    pub fn input(&mut self, input: InputState) {
        match input {
            InputState::Gamepad(_) => {}
            InputState::MouseAbs { x_norm, y_norm } => {
                use windows::Win32::UI::WindowsAndMessaging::*;
                if let Some(rect) = self.monitor {
                    unsafe {
                        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
                        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
                        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
                        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
                        let px = (rect.left - x) as i64
                            + (rect.right - rect.left - 1).max(0) as i64 * x_norm as i64 / 65535;
                        let py = (rect.top - y) as i64
                            + (rect.bottom - rect.top - 1).max(0) as i64 * y_norm as i64 / 65535;
                        Self::mouse(
                            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                            (px * 65535 / (w - 1).max(1) as i64).clamp(0, 65535) as i32,
                            (py * 65535 / (h - 1).max(1) as i64).clamp(0, 65535) as i32,
                            0,
                        );
                    }
                } else {
                    Self::mouse(
                        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
                        x_norm as i32,
                        y_norm as i32,
                        0,
                    );
                }
            }
            InputState::MouseRel { dx, dy } => {
                Self::mouse(MOUSEEVENTF_MOVE, dx as i32, dy as i32, 0)
            }
            InputState::MouseWheel { dx, dy } => {
                if dx != 0 {
                    Self::mouse(MOUSEEVENTF_HWHEEL, 0, 0, dx as i32 as u32);
                }
                if dy != 0 {
                    Self::mouse(MOUSEEVENTF_WHEEL, 0, 0, dy as i32 as u32);
                }
            }
            InputState::MouseBtn { button, pressed } => {
                let (down, up, data) = match button {
                    0 => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
                    1 => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
                    2 => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
                    3 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 1),
                    4 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 2),
                    _ => return,
                };
                let mut buttons = BUTTONS.lock().unwrap();
                if pressed {
                    if self.buttons.insert(button) {
                        let count = buttons.entry(button).or_default();
                        *count += 1;
                        if *count > 1 {
                            return;
                        }
                    } else {
                        return;
                    }
                } else if self.buttons.remove(&button) {
                    if let Some(count) = buttons.get_mut(&button) {
                        *count -= 1;
                        if *count > 0 {
                            return;
                        }
                        buttons.remove(&button);
                    }
                } else {
                    return;
                }
                Self::mouse(if pressed { down } else { up }, 0, 0, data);
            }
        }
    }
    pub fn release(&mut self) {
        for (scan, extended) in self.keys.clone() {
            self.key(scan, extended, false);
        }
        for button in self.buttons.clone() {
            self.input(InputState::MouseBtn {
                button,
                pressed: false,
            });
        }
    }
}
impl Drop for Injector {
    fn drop(&mut self) {
        self.release();
    }
}
