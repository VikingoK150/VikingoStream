use std::{
    net::TcpStream,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::Duration,
};
use vikingo_proto::{ControlMsg, MAX_CLIPBOARD_BYTES};
use windows::{
    core::w,
    Win32::{
        Foundation::*,
        System::{DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*},
        UI::WindowsAndMessaging::*,
    },
};
const CF_UNICODETEXT: u32 = 13;
pub type ClipboardWriters = Arc<Mutex<Vec<(u32, Arc<Mutex<TcpStream>>)>>>;
pub struct ClipboardSession {
    pub incoming: mpsc::Sender<String>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl ClipboardSession {
    #[allow(dead_code)]
    pub fn start(writer: Arc<Mutex<TcpStream>>) -> Self {
        Self::start_with(Arc::new(Mutex::new(vec![(0, writer)])), false)
    }
    #[allow(dead_code)]
    pub fn start_shared(writers: ClipboardWriters) -> Self {
        Self::start_with(writers, true)
    }
    fn start_with(writers: ClipboardWriters, broadcast_incoming: bool) -> Self {
        let (incoming, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let worker = thread::spawn(move || unsafe {
            let Ok(instance) = GetModuleHandleW(None) else {
                return;
            };
            let Ok(owner) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(instance.into()),
                None,
            ) else {
                return;
            };
            let broadcast = |value: &str| {
                let targets = writers.lock().unwrap().clone();
                for (_, writer) in targets {
                    let _ = (ControlMsg::ClipboardText {
                        text: value.to_owned(),
                    })
                    .write_to(&mut *writer.lock().unwrap());
                }
            };
            let mut last = read();
            let mut sequence = GetClipboardSequenceNumber();
            let mut pending = None;
            while !flag.load(Ordering::Acquire) {
                while let Ok(value) = rx.try_recv() {
                    pending = Some(value);
                }
                if let Some(value) = pending.as_ref() {
                    if last.as_ref() == Some(value) || write(owner, value) {
                        if broadcast_incoming && last.as_ref() != Some(value) {
                            broadcast(value);
                        }
                        last = pending.take();
                        sequence = GetClipboardSequenceNumber();
                    }
                } else if GetClipboardSequenceNumber() != sequence {
                    if let Some(value) = read() {
                        sequence = GetClipboardSequenceNumber();
                        if last.as_ref() != Some(&value) {
                            broadcast(&value);
                            last = Some(value);
                        }
                    }
                }
                thread::sleep(Duration::from_millis(150));
            }
            let _ = DestroyWindow(owner);
        });
        Self {
            incoming,
            stop,
            worker: Some(worker),
        }
    }
}
impl Drop for ClipboardSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
fn read() -> Option<String> {
    unsafe {
        OpenClipboard(None).ok()?;
        let result = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
            let global = HGLOBAL(handle.0);
            let size = GlobalSize(global);
            if size == 0 || size > MAX_CLIPBOARD_BYTES * 2 + 2 {
                return None;
            }
            let data = GlobalLock(global).cast::<u16>();
            if data.is_null() {
                return None;
            }
            let chars = std::slice::from_raw_parts(data, size / 2);
            let end = chars.iter().position(|c| *c == 0).unwrap_or(chars.len());
            let text = String::from_utf16(&chars[..end]).ok();
            let _ = GlobalUnlock(global);
            text.filter(|text| text.len() <= MAX_CLIPBOARD_BYTES)
        })();
        let _ = CloseClipboard();
        result
    }
}
#[allow(dead_code)]
pub fn copy_text(owner: HWND, value: &str) -> bool {
    write(owner, value)
}
fn write(owner: HWND, value: &str) -> bool {
    if value.len() > MAX_CLIPBOARD_BYTES {
        return false;
    }
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return false;
        }
        let result = (|| {
            let chars: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
            let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, chars.len() * 2) else {
                return false;
            };
            let data = GlobalLock(memory).cast::<u16>();
            if data.is_null() {
                let _ = GlobalFree(Some(memory));
                return false;
            }
            std::ptr::copy_nonoverlapping(chars.as_ptr(), data, chars.len());
            let _ = GlobalUnlock(memory);
            if EmptyClipboard().is_err()
                || SetClipboardData(CF_UNICODETEXT, Some(HANDLE(memory.0))).is_err()
            {
                let _ = GlobalFree(Some(memory));
                return false;
            }
            true
        })();
        let _ = CloseClipboard();
        result
    }
}
