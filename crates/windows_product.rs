use std::io;
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HWND, POINT},
        System::Registry::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const CLASSES: &str = r"Software\Classes";
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
fn set_value(path: &str, name: &str, value: &str) -> io::Result<()> {
    let (path, name, value) = (wide(path), wide(name), wide(value));
    unsafe {
        let mut key = HKEY::default();
        RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), &mut key).ok()?;
        let data = std::slice::from_raw_parts(value.as_ptr().cast::<u8>(), value.len() * 2);
        let result = RegSetValueExW(key, PCWSTR(name.as_ptr()), None, REG_SZ, Some(data)).ok();
        let _ = RegCloseKey(key);
        result?;
    }
    Ok(())
}
fn get_value(path: &str, name: &str) -> Option<String> {
    let (path, name) = (wide(path), wide(name));
    unsafe {
        let mut len = 0;
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut len),
        )
        .ok()
        .ok()?;
        let mut data = vec![0u16; len as usize / 2 + 1];
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut len),
        )
        .ok()
        .ok()?;
        Some(String::from_utf16_lossy(
            &data[..data.iter().position(|x| *x == 0).unwrap_or(data.len())],
        ))
    }
}
fn exe_command(arg: &str) -> io::Result<String> {
    Ok(format!("\"{}\" {arg}", std::env::current_exe()?.display()))
}
pub fn startup_enabled() -> bool {
    get_value(RUN, "VikingoStream") == exe_command("--minimized").ok()
}
pub fn set_startup(on: bool) -> io::Result<()> {
    if on {
        return set_value(RUN, "VikingoStream", &exe_command("--minimized")?);
    }
    if !startup_enabled() {
        return Ok(());
    }
    unsafe {
        let path = wide(RUN);
        let mut key = HKEY::default();
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            None,
            KEY_SET_VALUE,
            &mut key,
        )
        .ok()?;
        let result = RegDeleteValueW(key, w!("VikingoStream")).ok();
        let _ = RegCloseKey(key);
        result?;
    }
    Ok(())
}
fn associations() -> [String; 3] {
    [
        format!(r"{CLASSES}\.vikingo"),
        format!(r"{CLASSES}\VikingoStream.Profile"),
        format!(r"{CLASSES}\vikingo"),
    ]
}
pub fn associated() -> bool {
    let [extension, profile, protocol] = associations();
    get_value(&extension, "").as_deref() == Some("VikingoStream.Profile")
        && [profile, protocol].iter().all(|key| {
            get_value(&format!(r"{key}\shell\open\command"), "") == exe_command("\"%1\"").ok()
        })
}
pub fn associate(on: bool) -> io::Result<()> {
    let [extension, profile, protocol] = associations();
    if on {
        let cmd = exe_command("\"%1\"")?;
        set_value(&extension, "", "VikingoStream.Profile")?;
        set_value(&profile, "", "Perfil VikingoStream")?;
        set_value(&format!(r"{profile}\shell\open\command"), "", &cmd)?;
        set_value(&protocol, "", "URL:VikingoStream")?;
        set_value(&protocol, "URL Protocol", "")?;
        set_value(&format!(r"{protocol}\shell\open\command"), "", &cmd)?;
    } else if associated() {
        for key in [extension, profile, protocol] {
            let key = wide(&key);
            unsafe {
                RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr())).ok()?;
            }
        }
    }
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}
pub const TRAY_MESSAGE: u32 = WM_APP + 51;
pub struct Tray(NOTIFYICONDATAW);
impl Tray {
    pub fn new(hwnd: HWND) -> io::Result<Self> {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY_MESSAGE,
            ..Default::default()
        };
        unsafe {
            data.hIcon = LoadIconW(None, IDI_APPLICATION)?;
            let text = wide("VikingoStream");
            data.szTip[..text.len()].copy_from_slice(&text);
            if !Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(Self(data))
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.0);
        }
    }
}
pub fn tray_action(msg: *const std::ffi::c_void) -> Option<u32> {
    let msg = unsafe { &*(msg as *const MSG) };
    if msg.message != TRAY_MESSAGE {
        return None;
    }
    if msg.lParam.0 as u32 == WM_LBUTTONDBLCLK {
        return Some(1);
    }
    if msg.lParam.0 as u32 != WM_RBUTTONUP {
        return Some(0);
    }
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return Some(0);
        };
        let _ = AppendMenuW(menu, MF_STRING, 1, w!("Abrir VikingoStream"));
        let _ = AppendMenuW(menu, MF_STRING, 2, w!("Iniciar / Detener Host"));
        let _ = AppendMenuW(menu, MF_STRING, 3, w!("Salir"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(msg.hwnd);
        let action = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            None,
            msg.hwnd,
            None,
        )
        .0 as u32;
        let _ = DestroyMenu(menu);
        Some(action)
    }
}
#[test]
fn association_paths() {
    let paths = associations();
    assert_eq!(paths[0], r"Software\Classes\.vikingo");
    assert_eq!(paths[2], r"Software\Classes\vikingo");
    assert!(exe_command("\"%1\"").unwrap().ends_with(" \"%1\""));
}
