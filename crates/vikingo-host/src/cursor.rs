use std::{
    net::TcpStream,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use vikingo_proto::ControlMsg;
use windows::Win32::UI::WindowsAndMessaging::*;
pub struct CursorSession {
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl CursorSession {
    pub fn start(writer: Arc<Mutex<TcpStream>>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let worker = thread::spawn(move || unsafe {
            let cursors = [
                IDC_ARROW,
                IDC_IBEAM,
                IDC_HAND,
                IDC_WAIT,
                IDC_APPSTARTING,
                IDC_CROSS,
                IDC_NO,
                IDC_SIZEALL,
                IDC_SIZENS,
                IDC_SIZEWE,
                IDC_SIZENWSE,
                IDC_SIZENESW,
                IDC_HELP,
            ]
            .map(|id| LoadCursorW(None, id).ok());
            let mut previous = None;
            while !flag.load(Ordering::Acquire) {
                let mut info = CURSORINFO {
                    cbSize: std::mem::size_of::<CURSORINFO>() as u32,
                    ..Default::default()
                };
                if GetCursorInfo(&mut info).is_ok() {
                    let kind = if info.flags.0 & CURSOR_SHOWING.0 == 0 {
                        0
                    } else {
                        cursors
                            .iter()
                            .position(|cursor| *cursor == Some(info.hCursor))
                            .map(|i| i as u8 + 1)
                            .unwrap_or(1)
                    };
                    if previous != Some(kind) {
                        if (ControlMsg::CursorShape { kind })
                            .write_to(&mut *writer.lock().unwrap())
                            .is_err()
                        {
                            break;
                        }
                        previous = Some(kind);
                    }
                }
                thread::sleep(Duration::from_millis(25));
            }
        });
        Self {
            stop,
            worker: Some(worker),
        }
    }
}
impl Drop for CursorSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
