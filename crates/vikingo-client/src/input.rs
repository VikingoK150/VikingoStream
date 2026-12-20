use std::{
    collections::HashSet,
    net::{TcpStream, UdpSocket},
    sync::{Arc, Mutex},
    time::Instant,
};
use vikingo_proto::{input::InputState, ControlMsg, UdpHeader, UdpKind, UDP_HEADER_LEN};
use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::ClientToScreen,
    UI::{
        Input::{KeyboardAndMouse::*, *},
        WindowsAndMessaging::*,
    },
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shortcut {
    Fullscreen,
    Help,
    Mouse,
    Immersion,
    Hud,
    AndroidBar,
    SwitchMonitor,
    Disconnect,
}

fn shortcut(vk: u32, shift: bool, control: bool, alt: bool) -> Option<Shortcut> {
    if control {
        return None;
    }
    if !shift {
        return match (vk, alt) {
            (0x7a, false) | (0x0d, true) => Some(Shortcut::Fullscreen),
            _ => None,
        };
    }
    if alt {
        return None;
    }
    match vk {
        0x70 => Some(Shortcut::Help),
        0x71 => Some(Shortcut::Mouse),
        0x72 => Some(Shortcut::Immersion),
        0x73 => Some(Shortcut::Hud),
        0x74 => Some(Shortcut::AndroidBar),
        0x75 => Some(Shortcut::SwitchMonitor),
        0x7b => Some(Shortcut::Disconnect),
        _ => None,
    }
}

pub(crate) fn message_shortcut(msg: &MSG) -> Option<Shortcut> {
    if !matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) || msg.lParam.0 & (1 << 30) != 0 {
        return None;
    }
    unsafe {
        shortcut(
            msg.wParam.0 as u32,
            GetKeyState(VK_SHIFT.0 as i32) < 0,
            GetKeyState(VK_CONTROL.0 as i32) < 0,
            GetKeyState(VK_MENU.0 as i32) < 0,
        )
    }
}
pub struct InputCapture {
    tcp: Arc<Mutex<TcpStream>>,
    udp: UdpSocket,
    keys: HashSet<(u16, bool)>,
    buttons: HashSet<u8>,
    relative: bool,
    immersion: bool,
    android_host: bool,
    monitor_switch: bool,
    high_surrogate: Option<u16>,
    seq: u32,
    started: Instant,
}
impl InputCapture {
    pub fn new(tcp: Arc<Mutex<TcpStream>>, udp: UdpSocket, android_host: bool) -> Self {
        Self {
            tcp,
            udp,
            keys: HashSet::new(),
            buttons: HashSet::new(),
            relative: false,
            immersion: crate::cli_args().iter().any(|arg| arg == "--immersion"),
            android_host,
            monitor_switch: false,
            high_surrogate: None,
            seq: 0,
            started: Instant::now(),
        }
    }
    fn key(&mut self, scan: u16, extended: bool, pressed: bool) {
        if pressed {
            self.keys.insert((scan, extended));
        } else {
            self.keys.remove(&(scan, extended));
        }
        let _ = ControlMsg::KeyEvent {
            scancode: scan,
            extended,
            pressed,
        }
        .write_to(&mut *self.tcp.lock().unwrap());
    }
    fn send(&mut self, value: InputState) {
        let payload = value.encode();
        let mut packet = vec![0; UDP_HEADER_LEN];
        UdpHeader {
            kind: UdpKind::InputState,
            flags: 0,
            chunk_idx: 0,
            chunk_count: 1,
            seq_or_frame: self.seq,
            timestamp_us: self.started.elapsed().as_micros() as u64,
        }
        .encode(&mut packet)
        .unwrap();
        packet.extend(payload);
        let _ = self.udp.send(&packet);
        self.seq = self.seq.wrapping_add(1);
    }
    pub fn release(&mut self) {
        remove_immersion_hook();
        for (scan, extended) in std::mem::take(&mut self.keys) {
            self.key(scan, extended, false);
        }
        for button in std::mem::take(&mut self.buttons) {
            self.send(InputState::MouseBtn {
                button,
                pressed: false,
            });
        }
        if self.relative {
            unsafe {
                let _ = ClipCursor(None);
                while ShowCursor(true) < 0 {}
            }
            self.relative = false;
        }
    }
    fn toggle(&mut self, hwnd: HWND) {
        if self.relative {
            self.release();
            return;
        }
        unsafe {
            let device = RAWINPUTDEVICE {
                usUsagePage: 1,
                usUsage: 2,
                dwFlags: RAWINPUTDEVICE_FLAGS(0),
                hwndTarget: hwnd,
            };
            if RegisterRawInputDevices(&[device], std::mem::size_of::<RAWINPUTDEVICE>() as u32)
                .is_err()
            {
                return;
            }
            let mut r = RECT::default();
            if GetClientRect(hwnd, &mut r).is_err() {
                return;
            }
            let mut a = POINT {
                x: r.left,
                y: r.top,
            };
            let mut b = POINT {
                x: r.right,
                y: r.bottom,
            };
            let _ = ClientToScreen(hwnd, &mut a);
            let _ = ClientToScreen(hwnd, &mut b);
            let r = RECT {
                left: a.x,
                top: a.y,
                right: b.x,
                bottom: b.y,
            };
            if ClipCursor(Some(&r)).is_ok() {
                while ShowCursor(false) >= 0 {}
                self.relative = true;
            }
        }
    }
    pub fn enable_monitor_switch(&mut self, count: u8) {
        self.monitor_switch = count > 1;
    }
    pub fn switch_monitor(&self) {
        if !self.monitor_switch {
            return;
        }
        let _ = ControlMsg::SwitchMonitor { index: 255 }.write_to(&mut *self.tcp.lock().unwrap());
    }
    pub fn android_action(&self, action: u8) {
        let _ = ControlMsg::AndroidAction { action }.write_to(&mut *self.tcp.lock().unwrap());
    }
    fn text_input(&self, text: &str) {
        let _ = ControlMsg::TextInput {
            text: text.to_string(),
        }
        .write_to(&mut *self.tcp.lock().unwrap());
    }
    fn is_android_control_key(scan: u16, ctrl: bool) -> bool {
        matches!(
            scan,
            29 | 42 | 54 | 28 | 14 | 83 | 1 | 15 | 75 | 77 | 72 | 80 | 71 | 79 | 91 | 92
        ) || (ctrl && matches!(scan, 30 | 45 | 46 | 47))
    }
    pub fn relative(&self) -> bool {
        self.relative
    }
    pub fn immersion(&self) -> bool {
        self.immersion
    }
    pub fn focus(&mut self, hwnd: HWND) {
        for (scan, extended, pressed) in
            HOOK.with(|hook| std::mem::take(&mut hook.borrow_mut().events))
        {
            self.key(scan, extended, pressed);
        }
        unsafe {
            if GetForegroundWindow() != hwnd {
                remove_immersion_hook();
                if !self.keys.is_empty() || !self.buttons.is_empty() || self.relative {
                    self.release();
                }
            } else if self.immersion {
                install_immersion_hook(hwnd);
            }
        }
    }
    pub fn message(
        &mut self,
        hwnd: HWND,
        msg: &MSG,
        video_size: (u32, u32),
        bar_width: u32,
    ) -> bool {
        unsafe {
            let keydown = msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN;
            let keyup = msg.message == WM_KEYUP || msg.message == WM_SYSKEYUP;
            if keydown || keyup {
                let scan = ((msg.lParam.0 >> 16) & 255) as u16;
                let ext = (msg.lParam.0 & (1 << 24)) != 0;
                match message_shortcut(msg) {
                    Some(Shortcut::Disconnect) => {
                        self.release();
                        return false;
                    }
                    Some(Shortcut::Immersion) => {
                        self.immersion = !self.immersion;
                        if self.immersion {
                            install_immersion_hook(hwnd);
                        } else {
                            self.release();
                        }
                        println!("[client] immersion={}", self.immersion);
                        return true;
                    }
                    Some(Shortcut::Mouse) => {
                        self.toggle(hwnd);
                        return true;
                    }
                    Some(_) => return true,
                    None => {}
                }
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                if !self.android_host
                    || Self::is_android_control_key(scan, ctrl)
                    || (!keydown && self.keys.contains(&(scan, ext)))
                {
                    self.key(scan, ext, keydown);
                }
                return true;
            }
            if msg.message == WM_CHAR && self.android_host {
                let ch = (msg.wParam.0 & 0xFFFF) as u16;
                if (0xD800..=0xDBFF).contains(&ch) {
                    self.high_surrogate = Some(ch);
                } else if (0xDC00..=0xDFFF).contains(&ch) {
                    if let Some(hi) = self.high_surrogate.take() {
                        if let Ok(s) = String::from_utf16(&[hi, ch]) {
                            self.text_input(&s);
                        }
                    }
                } else {
                    self.high_surrogate = None;
                    if ch >= 0x20 && ch != 0x7F {
                        if let Some(c) = char::from_u32(ch as u32) {
                            let mut buf = [0u8; 4];
                            self.text_input(c.encode_utf8(&mut buf));
                        }
                    }
                }
                return true;
            }
            if msg.message == WM_KILLFOCUS {
                self.release();
                return true;
            }
            if msg.message == WM_INPUT && self.relative {
                let mut raw = RAWINPUT::default();
                let mut size = std::mem::size_of::<RAWINPUT>() as u32;
                if GetRawInputData(
                    HRAWINPUT(msg.lParam.0 as *mut _),
                    RID_INPUT,
                    Some((&mut raw as *mut RAWINPUT).cast()),
                    &mut size,
                    std::mem::size_of::<RAWINPUTHEADER>() as u32,
                ) != u32::MAX
                    && raw.header.dwType == RIM_TYPEMOUSE.0
                {
                    let mouse = raw.data.mouse;
                    if mouse.lLastX != 0 || mouse.lLastY != 0 {
                        self.send(InputState::MouseRel {
                            dx: mouse.lLastX.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                            dy: mouse.lLastY.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                        });
                    }
                }
            }
            let x = (msg.lParam.0 as u16 as i16) as i32;
            let y = ((msg.lParam.0 >> 16) as u16 as i16) as i32;
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            let w = r.right - r.left;
            let h = r.bottom - r.top;
            let fit = crate::overlay::fit_video(
                w.max(0) as u32,
                h.max(0) as u32,
                video_size.0,
                video_size.1,
                bar_width,
            );
            let (vw, vh, left, top) = (
                fit.width as i32,
                fit.height as i32,
                fit.left as i32,
                fit.top as i32,
            );
            let inside = vw > 0 && vh > 0 && x >= left && x < left + vw && y >= top && y < top + vh;
            if msg.message == WM_MOUSEMOVE && !self.relative && inside {
                self.send(InputState::MouseAbs {
                    x_norm: (((x - left) as i64 * 65535) / (vw - 1).max(1) as i64) as u16,
                    y_norm: (((y - top) as i64 * 65535) / (vh - 1).max(1) as i64) as u16,
                });
            }
            let button = match msg.message {
                WM_LBUTTONDOWN => Some((0, true)),
                WM_LBUTTONUP => Some((0, false)),
                WM_RBUTTONDOWN => Some((1, true)),
                WM_RBUTTONUP => Some((1, false)),
                WM_MBUTTONDOWN => Some((2, true)),
                WM_MBUTTONUP => Some((2, false)),
                WM_XBUTTONDOWN => Some((if msg.wParam.0 >> 16 == 1 { 3 } else { 4 }, true)),
                WM_XBUTTONUP => Some((if msg.wParam.0 >> 16 == 1 { 3 } else { 4 }, false)),
                _ => None,
            };
            if let Some((button, pressed)) = button {
                if (!pressed && self.buttons.contains(&button)) || self.relative || inside {
                    if pressed {
                        self.buttons.insert(button);
                    } else {
                        self.buttons.remove(&button);
                    }
                    self.send(InputState::MouseBtn { button, pressed });
                }
            }
            if msg.message == WM_MOUSEWHEEL || msg.message == WM_MOUSEHWHEEL {
                let delta = (msg.wParam.0 >> 16) as u16 as i16;
                if self.android_host
                    && msg.message == WM_MOUSEWHEEL
                    && GetKeyState(VK_CONTROL.0 as i32) < 0
                    && delta != 0
                {
                    self.android_action(if delta > 0 { 9 } else { 10 });
                    return true;
                }
                self.send(InputState::MouseWheel {
                    dx: if msg.message == WM_MOUSEHWHEEL {
                        delta
                    } else {
                        0
                    },
                    dy: if msg.message == WM_MOUSEWHEEL {
                        delta
                    } else {
                        0
                    },
                });
            }
            true
        }
    }
}
impl Drop for InputCapture {
    fn drop(&mut self) {
        self.release();
    }
}

use std::cell::RefCell;
struct HookState {
    handle: Option<HHOOK>,
    hwnd: HWND,
    blocked: HashSet<u32>,
    events: Vec<(u16, bool, bool)>,
}
thread_local! {static HOOK:RefCell<HookState>=RefCell::new(HookState{handle:None,hwnd:HWND::default(),blocked:HashSet::new(),events:Vec::new()});}
fn install_immersion_hook(hwnd: HWND) {
    HOOK.with(|state| {
        let mut state = state.borrow_mut();
        if state.handle.is_some() {
            return;
        }
        unsafe {
            let instance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)
                .ok()
                .map(Into::into);
            match SetWindowsHookExW(WH_KEYBOARD_LL, Some(immersion_callback), instance, 0) {
                Ok(handle) => {
                    state.handle = Some(handle);
                    state.hwnd = hwnd;
                }
                Err(e) => eprintln!("[client] immersion hook: {e}"),
            }
        }
    });
}
pub fn remove_immersion_hook() {
    HOOK.with(|state| {
        let mut state = state.borrow_mut();
        if let Some(handle) = state.handle.take() {
            unsafe {
                let _ = UnhookWindowsHookEx(handle);
            }
        }
        state.blocked.clear();
    });
}
unsafe extern "system" fn immersion_callback(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code < 0 || lp.0 == 0 {
            return CallNextHookEx(None, code, wp, lp);
        }
        let data = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let down = wp.0 == WM_KEYDOWN as usize || wp.0 == WM_SYSKEYDOWN as usize;
        let up = wp.0 == WM_KEYUP as usize || wp.0 == WM_SYSKEYUP as usize;
        if !down && !up {
            return CallNextHookEx(None, code, wp, lp);
        }
        let consumed = HOOK.with(|hook| {
            let mut state = hook.borrow_mut();
            if state.handle.is_none() || GetForegroundWindow() != state.hwnd {
                return false;
            }
            let vk = data.vkCode;
            let control = GetAsyncKeyState(VK_CONTROL.0 as i32) < 0;
            let alt =
                (data.flags.0 & LLKHF_ALTDOWN.0) != 0 || GetAsyncKeyState(VK_MENU.0 as i32) < 0;
            let shift = GetAsyncKeyState(VK_SHIFT.0 as i32) < 0;
            if shortcut(vk, shift, control, alt).is_some() {
                return false;
            }
            let win = state.blocked.contains(&(VK_LWIN.0 as u32))
                || state.blocked.contains(&(VK_RWIN.0 as u32));
            let block = state.blocked.contains(&vk)
                || down
                    && (vk == VK_LWIN.0 as u32
                        || vk == VK_RWIN.0 as u32
                        || alt && (vk == VK_TAB.0 as u32 || vk == VK_F4.0 as u32)
                        || control && vk == VK_ESCAPE.0 as u32
                        || win && (vk == 0x44 || vk == VK_TAB.0 as u32));
            if block {
                if down {
                    state.blocked.insert(vk);
                } else {
                    state.blocked.remove(&vk);
                }
                state.events.push((
                    data.scanCode as u16,
                    data.flags.0 & LLKHF_EXTENDED.0 != 0,
                    down,
                ));
            }
            block
        });
        if consumed {
            LRESULT(1)
        } else {
            CallNextHookEx(None, code, wp, lp)
        }
    }
}

#[cfg(test)]
#[test]
fn shift_function_shortcuts_preserve_altgr() {
    for (vk, expected) in [
        (0x70, Shortcut::Help),
        (0x71, Shortcut::Mouse),
        (0x72, Shortcut::Immersion),
        (0x73, Shortcut::Hud),
        (0x74, Shortcut::AndroidBar),
        (0x75, Shortcut::SwitchMonitor),
        (0x7b, Shortcut::Disconnect),
    ] {
        assert_eq!(shortcut(vk, true, false, false), Some(expected));
        assert_eq!(shortcut(vk, false, false, false), None);
        assert_eq!(shortcut(vk, true, true, false), None);
        assert_eq!(shortcut(vk, true, false, true), None);
        assert_eq!(shortcut(vk, true, true, true), None);
    }
    assert_eq!(shortcut(0x51, false, true, true), None);
    assert_eq!(shortcut(0x51, true, true, true), None);
    assert_eq!(
        shortcut(0x7a, false, false, false),
        Some(Shortcut::Fullscreen)
    );
    assert_eq!(
        shortcut(0x0d, false, false, true),
        Some(Shortcut::Fullscreen)
    );
    assert_eq!(shortcut(0x7a, true, true, false), None);
}
