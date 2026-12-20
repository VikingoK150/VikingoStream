use std::{sync::mpsc, thread, time::Duration};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::*,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

pub struct Privacy {
    stop: mpsc::Sender<()>,
    worker: Option<thread::JoinHandle<()>>,
}

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = UnregisterHotKey(Some(self.0), 1);
            let _ = DestroyWindow(self.0);
        }
    }
}

impl Privacy {
    pub fn start() -> Result<Self> {
        let (stop, rx) = mpsc::channel();
        let (ready, result) = mpsc::sync_channel(1);
        let worker = thread::spawn(move || unsafe {
            let setup = (|| -> Result<Window> {
                let r = crate::video_native::selected_rect()
                    .ok_or_else(|| windows::core::Error::from_hresult(E_FAIL))?;
                let hwnd = CreateWindowExW(
                    WS_EX_TOPMOST
                        | WS_EX_LAYERED
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE,
                    w!("STATIC"),
                    w!(""),
                    WS_POPUP | WINDOW_STYLE(4),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    None,
                    None,
                    None,
                    None,
                )?;
                let window = Window(hwnd);
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
                SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)?;
                let mut affinity = 0;
                GetWindowDisplayAffinity(hwnd, &mut affinity)?;
                if affinity != WDA_EXCLUDEFROMCAPTURE.0 {
                    return Err(windows::core::Error::from_hresult(E_FAIL));
                }
                RegisterHotKey(
                    Some(hwnd),
                    1,
                    MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                    0x50,
                )?;
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                Ok(window)
            })();
            let window = match setup {
                Ok(window) => {
                    let _ = ready.send(Ok(()));
                    window
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                    return;
                }
            };
            println!("[host-privacy] WDA_EXCLUDEFROMCAPTURE verified");
            let mut selected =
                crate::video_native::ACTIVE_MONITOR.load(std::sync::atomic::Ordering::Acquire);
            loop {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_HOTKEY {
                        println!("[host-privacy] disabled by emergency shortcut");
                        return;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let next =
                    crate::video_native::ACTIVE_MONITOR.load(std::sync::atomic::Ordering::Acquire);
                if next != selected {
                    if let Some(r) = crate::video_native::selected_rect() {
                        let _ = SetWindowPos(
                            window.0,
                            Some(HWND_TOPMOST),
                            r.left,
                            r.top,
                            r.right - r.left,
                            r.bottom - r.top,
                            SWP_NOACTIVATE,
                        );
                    }
                    selected = next;
                }
                if !matches!(
                    rx.recv_timeout(Duration::from_millis(100)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    break;
                }
            }
        });
        match result.recv() {
            Ok(Ok(())) => Ok(Self {
                stop,
                worker: Some(worker),
            }),
            Ok(Err(error)) => {
                let _ = worker.join();
                Err(error)
            }
            Err(_) => {
                let _ = worker.join();
                Err(windows::core::Error::from_hresult(E_FAIL))
            }
        }
    }
}
impl Drop for Privacy {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[test]
fn exclusion_affinity_is_not_monitor_only() {
    assert_eq!(WDA_EXCLUDEFROMCAPTURE.0, 0x11);
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("Privacy test"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let window = Window(hwnd);
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA).unwrap();
        SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).unwrap();
        let mut affinity = 0;
        GetWindowDisplayAffinity(hwnd, &mut affinity).unwrap();
        assert_eq!(affinity, 0x11);
        drop(window);
        assert!(!IsWindow(Some(hwnd)).as_bool());
    }
}
