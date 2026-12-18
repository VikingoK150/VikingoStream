use gilrs::{Axis, Button, Gilrs};
use std::{
    net::UdpSocket,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use vikingo_proto::{input::Gamepad, UdpHeader, UdpKind, UDP_HEADER_LEN};
pub struct GamepadSender {
    stop: Arc<AtomicBool>,
    pub connected: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
    pub rumble: Arc<Mutex<Option<(u8, u8)>>>,
}
impl GamepadSender {
    pub fn start(udp: UdpSocket) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let connected = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let state = connected.clone();
        let rumble = Arc::new(Mutex::new(None));
        let rumble_worker = rumble.clone();
        let worker = thread::spawn(move || {
            let mut gilrs = Gilrs::new()
                .map_err(|e| eprintln!("[client-gamepad] gilrs: {e}"))
                .ok();
            let mut sony = SonyRawInput::new()
                .map_err(|e| eprintln!("[client-gamepad] Raw Input: {e}"))
                .ok();
            let start = Instant::now();
            let mut seq = 0u32;
            let mut was_connected = false;
            let mut previous_source = String::new();
            println!("[client-gamepad] polling HID");
            while !flag.load(Ordering::Relaxed) {
                if let Some(gilrs) = gilrs.as_mut() {
                    while gilrs.next_event().is_some() {}
                }
                if let Some(sony) = sony.as_mut() {
                    sony.pump();
                    if let Some((large, small)) = rumble_worker.lock().unwrap().take() {
                        sony.rumble(large, small);
                    }
                }
                let raw = sony.as_ref().and_then(|sony| sony.current());
                let mut source = raw
                    .as_ref()
                    .map(|(_, source)| source.clone())
                    .unwrap_or_default();
                let current = if let Some((report, _)) = raw {
                    Some(report)
                } else {
                    gilrs
                        .as_ref()
                        .and_then(|gilrs| gilrs.gamepads().next())
                        .map(|(_, p)| {
                            source = format!("gilrs/WGI {}", p.name());
                            let mut buttons = 0;
                            for (button, mask) in [
                                (Button::DPadUp, 1),
                                (Button::DPadDown, 2),
                                (Button::DPadLeft, 4),
                                (Button::DPadRight, 8),
                                (Button::Start, 16),
                                (Button::Select, 32),
                                (Button::LeftThumb, 64),
                                (Button::RightThumb, 128),
                                (Button::LeftTrigger, 256),
                                (Button::RightTrigger, 512),
                                (Button::Mode, 1024),
                                (Button::South, 4096),
                                (Button::East, 8192),
                                (Button::West, 16384),
                                (Button::North, 32768),
                            ] {
                                if p.is_pressed(button) {
                                    buttons |= mask;
                                }
                            }
                            let axis = |a| (p.value(a).clamp(-1.0, 1.0) * 32767.0) as i16;
                            let trigger = |a, b| {
                                let value = p
                                    .value(a)
                                    .max(p.button_data(b).map(|data| data.value()).unwrap_or(0.0))
                                    .clamp(0.0, 1.0);
                                if value == 0.0 && p.is_pressed(b) {
                                    255
                                } else {
                                    (value * 255.0) as u8
                                }
                            };
                            Gamepad {
                                buttons,
                                lt: trigger(Axis::LeftZ, Button::LeftTrigger2),
                                rt: trigger(Axis::RightZ, Button::RightTrigger2),
                                lx: axis(Axis::LeftStickX),
                                ly: axis(Axis::LeftStickY),
                                rx: axis(Axis::RightStickX),
                                ry: axis(Axis::RightStickY),
                            }
                        })
                };
                state.store(current.is_some(), Ordering::Relaxed);
                if current.is_some() != was_connected || source != previous_source {
                    println!(
                        "[client-gamepad] connected={} source={}",
                        current.is_some(),
                        if source.is_empty() { "none" } else { &source }
                    );
                    previous_source = source;
                }
                if current.is_some() || was_connected {
                    send(&udp, current.unwrap_or_default(), seq, start);
                    seq = seq.wrapping_add(1);
                }
                was_connected = current.is_some();
                thread::sleep(Duration::from_millis(8));
            }
            if was_connected {
                send(&udp, Gamepad::default(), seq, start);
            }
            if let Some(sony) = sony.as_mut() {
                sony.rumble(0, 0);
            }
            state.store(false, Ordering::Relaxed);
        });
        Self {
            stop,
            connected,
            rumble,
            worker: Some(worker),
        }
    }
}
fn send(udp: &UdpSocket, state: Gamepad, seq: u32, start: Instant) {
    let mut data = vec![0; UDP_HEADER_LEN];
    UdpHeader {
        kind: UdpKind::InputState,
        flags: 0,
        chunk_idx: 0,
        chunk_count: 1,
        seq_or_frame: seq,
        timestamp_us: start.elapsed().as_micros() as u64,
    }
    .encode(&mut data)
    .unwrap();
    data.extend(state.encode());
    let _ = udp.send(&data);
}
impl Drop for GamepadSender {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

use std::collections::HashMap;
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::*, WindowsAndMessaging::*},
    },
};

struct SonyRawInput {
    hwnd: HWND,
    devices: HashMap<usize, (u32, String)>,
    bluetooth: HashMap<usize, bool>,
    paths: HashMap<usize, Vec<u16>>,
    reports: HashMap<usize, (Gamepad, Instant)>,
}
impl SonyRawInput {
    fn new() -> Result<Self> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(raw_window_proc),
                hInstance: instance,
                lpszClassName: w!("VikingoSonyHid"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(windows::core::Error::from_thread());
            }
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("VikingoSonyHid"),
                w!("VikingoSonyHid"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(instance),
                None,
            )?;
            let registrations = [4, 5].map(|usage| RAWINPUTDEVICE {
                usUsagePage: 1,
                usUsage: usage,
                dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
                hwndTarget: hwnd,
            });
            if let Err(e) = RegisterRawInputDevices(
                &registrations,
                std::mem::size_of::<RAWINPUTDEVICE>() as u32,
            ) {
                let _ = DestroyWindow(hwnd);
                return Err(e);
            }
            Ok(Self {
                hwnd,
                devices: HashMap::new(),
                bluetooth: HashMap::new(),
                paths: HashMap::new(),
                reports: HashMap::new(),
            })
        }
    }
    fn pump(&mut self) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, Some(self.hwnd), 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_INPUT {
                    self.read(HRAWINPUT(msg.lParam.0 as *mut _));
                } else if msg.message == WM_INPUT_DEVICE_CHANGE && msg.wParam.0 == 2 {
                    let id = msg.lParam.0 as usize;
                    self.rumble_device(id, 0, 0);
                    self.devices.remove(&id);
                    self.bluetooth.remove(&id);
                    self.paths.remove(&id);
                    self.reports.remove(&id);
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    fn read(&mut self, handle: HRAWINPUT) {
        unsafe {
            let header_size = std::mem::size_of::<RAWINPUTHEADER>();
            let mut size = 0u32;
            if GetRawInputData(handle, RID_INPUT, None, &mut size, header_size as u32) == u32::MAX
                || (size as usize) < header_size + 8
                || size > 65536
            {
                return;
            }
            let mut storage = vec![0usize; (size as usize).div_ceil(std::mem::size_of::<usize>())];
            let got = GetRawInputData(
                handle,
                RID_INPUT,
                Some(storage.as_mut_ptr().cast()),
                &mut size,
                header_size as u32,
            );
            if got == u32::MAX
                || (got as usize) < header_size + 8
                || got as usize > storage.len() * std::mem::size_of::<usize>()
            {
                return;
            }
            let header = std::ptr::read_unaligned(storage.as_ptr().cast::<RAWINPUTHEADER>());
            if header.dwType != RIM_TYPEHID.0 {
                return;
            }
            let id = header.hDevice.0 as usize;
            if !self.devices.contains_key(&id) {
                let mut info = RID_DEVICE_INFO {
                    cbSize: std::mem::size_of::<RID_DEVICE_INFO>() as u32,
                    ..Default::default()
                };
                let mut info_len = info.cbSize;
                if GetRawInputDeviceInfoW(
                    Some(header.hDevice),
                    RIDI_DEVICEINFO,
                    Some((&mut info as *mut RID_DEVICE_INFO).cast()),
                    &mut info_len,
                ) == u32::MAX
                    || info.dwType != RIM_TYPEHID
                {
                    return;
                }
                let hid = info.Anonymous.hid;
                if hid.dwVendorId != 0x054c
                    || !matches!(hid.dwProductId, 0x05c4 | 0x09cc | 0x0ce6)
                    || hid.usUsagePage != 1
                    || !matches!(hid.usUsage, 4 | 5)
                {
                    return;
                }
                let name = match hid.dwProductId {
                    0x05c4 => "DualShock 4 v1",
                    0x09cc => "DualShock 4 v2",
                    _ => "DualSense",
                };
                let mut length = 0;
                let _ = GetRawInputDeviceInfoW(
                    Some(header.hDevice),
                    RIDI_DEVICENAME,
                    None,
                    &mut length,
                );
                if length > 0 && length < 32768 {
                    let mut name = vec![0u16; length as usize + 1];
                    let mut len = length;
                    if GetRawInputDeviceInfoW(
                        Some(header.hDevice),
                        RIDI_DEVICENAME,
                        Some(name.as_mut_ptr().cast()),
                        &mut len,
                    ) != u32::MAX
                    {
                        self.paths.insert(id, name);
                    }
                }
                self.devices.insert(
                    id,
                    (
                        hid.dwProductId,
                        format!("RawInput Sony {name} VID_054C&PID_{:04X}", hid.dwProductId),
                    ),
                );
            }
            let product = self.devices[&id].0;
            let bytes = std::slice::from_raw_parts(storage.as_ptr().cast::<u8>(), got as usize);
            let report_size =
                u32::from_le_bytes(bytes[header_size..header_size + 4].try_into().unwrap())
                    as usize;
            let count =
                u32::from_le_bytes(bytes[header_size + 4..header_size + 8].try_into().unwrap())
                    as usize;
            if report_size == 0 || count > (bytes.len() - header_size - 8) / report_size {
                return;
            }
            for report in bytes[header_size + 8..header_size + 8 + report_size * count]
                .chunks_exact(report_size)
            {
                if let Some(value) = decode_sony(product, report) {
                    self.bluetooth.insert(
                        id,
                        report[0] == 0x11 || (report[0] == 1 && report.len() < 64),
                    );
                    self.reports.insert(id, (value, Instant::now()));
                }
            }
        }
    }
    fn rumble(&self, large: u8, small: u8) {
        if let Some((id, _)) = self.reports.iter().max_by_key(|(_, (_, seen))| *seen) {
            self.rumble_device(*id, large, small);
        }
    }
    fn rumble_device(&self, id: usize, large: u8, small: u8) {
        use windows::{
            core::PCWSTR,
            Win32::{Devices::HumanInterfaceDevice::HidD_SetOutputReport, Storage::FileSystem::*},
        };
        let Some((product, _)) = self.devices.get(&id) else {
            return;
        };
        if !matches!(product, 0x05c4 | 0x09cc) {
            return;
        }
        let Some(path) = self.paths.get(&id) else {
            return;
        };
        let report = ds4_rumble(
            self.bluetooth.get(&id).copied().unwrap_or(false),
            large,
            small,
        );
        unsafe {
            if let Ok(handle) = CreateFileW(
                PCWSTR(path.as_ptr()),
                GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            ) {
                let _ = HidD_SetOutputReport(handle, report.as_ptr().cast(), report.len() as u32);
                let _ = CloseHandle(handle);
            }
        }
    }
    fn current(&self) -> Option<(Gamepad, String)> {
        self.reports
            .iter()
            .max_by_key(|(_, (_, seen))| *seen)
            .and_then(|(id, (report, _))| {
                self.devices
                    .get(id)
                    .map(|(_, source)| (*report, source.clone()))
            })
    }
}
unsafe extern "system" fn raw_window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
impl Drop for SonyRawInput {
    fn drop(&mut self) {
        unsafe {
            let registrations = [4, 5].map(|usage| RAWINPUTDEVICE {
                usUsagePage: 1,
                usUsage: usage,
                dwFlags: RIDEV_REMOVE,
                hwndTarget: HWND::default(),
            });
            let _ = RegisterRawInputDevices(
                &registrations,
                std::mem::size_of::<RAWINPUTDEVICE>() as u32,
            );
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn axis(value: u8) -> i16 {
    let centered = value as i32 - 128;
    if centered < 0 {
        (centered * 256) as i16
    } else {
        (centered * 32767 / 127) as i16
    }
}
fn inverted_axis(value: u8) -> i16 {
    if value == 0 {
        32767
    } else if value == 255 {
        -32768
    } else {
        -axis(value)
    }
}
fn decode_sony(product: u32, report: &[u8]) -> Option<Gamepad> {
    let id = *report.first()?;
    let (sticks, buttons, triggers) = if product == 0x0ce6 {
        match id {
            0x31 => (2, 9, 6),
            0x01 if report.len() >= 12 => (1, 8, 5),
            0x01 => (1, 5, 8),
            _ => return None,
        }
    } else {
        match id {
            0x01 => (1, 5, 8),
            0x11 => (3, 7, 10),
            _ => return None,
        }
    };
    let axes = report.get(sticks..sticks + 4)?;
    let btn = report.get(buttons..buttons + 3)?;
    let analog = report.get(triggers..triggers + 2)?;
    let mut flags = match btn[0] & 15 {
        0 => 1,
        1 => 1 | 8,
        2 => 8,
        3 => 8 | 2,
        4 => 2,
        5 => 2 | 4,
        6 => 4,
        7 => 4 | 1,
        _ => 0,
    };
    for (bit, mask) in [
        (0x10, 0x4000),
        (0x20, 0x1000),
        (0x40, 0x2000),
        (0x80, 0x8000),
    ] {
        if btn[0] & bit != 0 {
            flags |= mask;
        }
    }
    for (bit, mask) in [
        (1, 0x100),
        (2, 0x200),
        (0x10, 0x20),
        (0x20, 0x10),
        (0x40, 0x40),
        (0x80, 0x80),
    ] {
        if btn[1] & bit != 0 {
            flags |= mask;
        }
    }
    if btn[2] & 1 != 0 {
        flags |= 0x400;
    }
    Some(Gamepad {
        buttons: flags,
        lt: analog[0],
        rt: analog[1],
        lx: axis(axes[0]),
        ly: inverted_axis(axes[1]),
        rx: axis(axes[2]),
        ry: inverted_axis(axes[3]),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn payload() -> [u8; 9] {
        [0, 0, 255, 255, 0x21, 0x33, 1, 64, 200]
    }
    fn expected() -> Gamepad {
        Gamepad {
            buttons: 1 | 8 | 0x1000 | 0x100 | 0x200 | 0x20 | 0x10 | 0x400,
            lt: 64,
            rt: 200,
            lx: -32768,
            ly: 32767,
            rx: 32767,
            ry: -32768,
        }
    }
    #[test]
    fn dualshock_usb() {
        let mut report = [0u8; 64];
        report[0] = 1;
        report[1..10].copy_from_slice(&payload());
        assert_eq!(decode_sony(0x05c4, &report), Some(expected()));
    }
    #[test]
    fn dualshock_bluetooth_full() {
        let mut report = [0u8; 78];
        report[0] = 0x11;
        report[3..12].copy_from_slice(&payload());
        assert_eq!(decode_sony(0x09cc, &report), Some(expected()));
    }
    #[test]
    fn dualshock_bluetooth_short() {
        let mut report = [0u8; 10];
        report[0] = 1;
        report[1..].copy_from_slice(&payload());
        assert_eq!(decode_sony(0x09cc, &report), Some(expected()));
    }
}

fn ds4_rumble(bt: bool, large: u8, small: u8) -> Vec<u8> {
    let mut report = vec![0; if bt { 78 } else { 32 }];
    if bt {
        report[0] = 0x11;
        report[1] = 0xc0;
        report[2] = 0x20;
        report[3] = 0x01;
        report[6] = small;
        report[7] = large;
        let mut crc = 0xffffffffu32;
        for byte in std::iter::once(0xa2).chain(report[..74].iter().copied()) {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb88320u32 & (0u32.wrapping_sub(crc & 1)));
            }
        }
        report[74..].copy_from_slice(&(!crc).to_le_bytes());
    } else {
        report[0] = 0x05;
        report[1] = 0x01;
        report[4] = small;
        report[5] = large;
    }
    report
}
#[cfg(test)]
#[test]
fn rumble_reports() {
    let usb = ds4_rumble(false, 170, 22);
    assert_eq!((usb[0], usb[4], usb[5]), (5, 22, 170));
    let bt = ds4_rumble(true, 170, 22);
    assert_eq!((bt.len(), bt[0], bt[6], bt[7]), (78, 0x11, 22, 170));
    assert_ne!(&bt[74..], &[0; 4]);
    let off = ds4_rumble(true, 0, 0);
    assert_eq!(&off[6..8], &[0, 0]);
}
