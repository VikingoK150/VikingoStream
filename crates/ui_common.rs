use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    io::{self, BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
};
use windows::{
    core::{w, Result, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Console::*, LibraryLoader::GetModuleHandleW},
        UI::{Controls::*, HiDpi::*, WindowsAndMessaging::*},
    },
};
thread_local! {
    static EVENTS:RefCell<Vec<u16>>=const{RefCell::new(Vec::new())};
    static THEME:RefCell<Option<Theme>>=const{RefCell::new(None)};
}
pub const CLOSE: u16 = u16::MAX;
#[allow(dead_code)] // Used by the client launcher.
pub const SHORTCUTS:&str="F11 / Alt+Enter — Pantalla completa\r\nShift+F2 — Mouse de juego / escritorio\r\nShift+F3 — Modo Inmersión\r\nShift+F4 — HUD de rendimiento\r\nShift+F1 — Ayuda rápida\r\nShift+F12 — Desconectar sesión";
fn color(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}
const BG: COLORREF = COLORREF(0x2a170f);
const CARD: COLORREF = COLORREF(0x3b291e);
const BORDER: COLORREF = COLORREF(0x554133);
const INPUT: COLORREF = COLORREF(0x20120b);
const TEXT: COLORREF = COLORREF(0xfcfaf8);
const MUTED: COLORREF = COLORREF(0xb8a394);
const ACCENT: COLORREF = COLORREF(0xe9a50e);
const HOVER: COLORREF = COLORREF(0xf8bd38);
const RED: COLORREF = COLORREF(0x4444ef);
pub fn attach_cli_console() {
    if std::env::args_os().len() <= 1 {
        return;
    }
    unsafe {
        let stdout = GetStdHandle(STD_OUTPUT_HANDLE)
            .ok()
            .filter(|handle| !handle.is_invalid());
        if stdout.is_some() {
            return;
        }
        let stderr = GetStdHandle(STD_ERROR_HANDLE)
            .ok()
            .filter(|handle| !handle.is_invalid());
        if AttachConsole(ATTACH_PARENT_PROCESS).is_ok() {
            if let Some(stderr) = stderr {
                let _ = SetStdHandle(STD_ERROR_HANDLE, stderr);
            }
        }
    }
}
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
pub fn folder() -> io::Result<PathBuf> {
    std::env::current_exe()?
        .parent()
        .map(|p| p.to_path_buf())
        .ok_or_else(|| io::Error::other("Executable folder unavailable"))
}
struct Card {
    rect: RECT,
    title: String,
}
struct Theme {
    dpi: u32,
    font: HFONT,
    semibold: HFONT,
    brand: HFONT,
    mono: HFONT,
    bg: HBRUSH,
    card: HBRUSH,
    input: HBRUSH,
    cards: Vec<Card>,
    badge: String,
    buttons: HashSet<usize>,
    checks: HashMap<usize, bool>,
    editors: HashSet<usize>,
    accent_labels: HashSet<usize>,
    hovered: usize,
}
impl Theme {
    fn scale(&self, v: i32) -> i32 {
        v * self.dpi as i32 / 96
    }
    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.scale(x),
            top: self.scale(y),
            right: self.scale(x + w),
            bottom: self.scale(y + h),
        }
    }
}
impl Drop for Theme {
    fn drop(&mut self) {
        unsafe {
            for font in [self.font, self.semibold, self.brand, self.mono] {
                let _ = DeleteObject(HGDIOBJ(font.0));
            }
            for brush in [self.bg, self.card, self.input] {
                let _ = DeleteObject(HGDIOBJ(brush.0));
            }
        }
    }
}
unsafe fn font(dpi: u32, height: i32, weight: i32, face: PCWSTR) -> HFONT {
    unsafe {
        CreateFontW(
            -height * dpi as i32 / 96,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            DEFAULT_PITCH.0 as u32,
            face,
        )
    }
}
unsafe fn fill(dc: HDC, rect: &RECT, brush: HBRUSH) {
    unsafe {
        let _ = FillRect(dc, rect, brush);
    }
}
unsafe fn rounded(dc: HDC, r: RECT, background: COLORREF, edge: COLORREF, radius: i32) {
    unsafe {
        let brush = CreateSolidBrush(background);
        let pen = CreatePen(PS_SOLID, 1, edge);
        let ob = SelectObject(dc, HGDIOBJ(brush.0));
        let op = SelectObject(dc, HGDIOBJ(pen.0));
        let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(dc, ob);
        SelectObject(dc, op);
        let _ = DeleteObject(HGDIOBJ(brush.0));
        let _ = DeleteObject(HGDIOBJ(pen.0));
    }
}
unsafe fn draw(
    dc: HDC,
    text: &str,
    mut rect: RECT,
    font: HFONT,
    tint: COLORREF,
    flags: DRAW_TEXT_FORMAT,
) {
    unsafe {
        let old = SelectObject(dc, HGDIOBJ(font.0));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, tint);
        let mut chars: Vec<u16> = text.encode_utf16().collect();
        DrawTextW(dc, &mut chars, &mut rect, flags | DT_NOPREFIX);
        SelectObject(dc, old);
    }
}
unsafe fn paint_launcher(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        THEME.with(|theme| {
            if let Some(theme) = theme.borrow().as_ref() {
                let mut rect = RECT::default();
                let _ = GetClientRect(hwnd, &mut rect);
                fill(dc, &rect, theme.bg);
                draw(
                    dc,
                    "VikingoStream",
                    theme.rect(28, 16, 360, 43),
                    theme.brand,
                    TEXT,
                    DT_SINGLELINE,
                );
                draw(
                    dc,
                    "Streaming LAN de baja latencia · v1.2",
                    theme.rect(30, 57, 490, 24),
                    theme.font,
                    MUTED,
                    DT_SINGLELINE,
                );
                let badge = theme.rect(505, 28, 150, 32);
                rounded(
                    dc,
                    badge,
                    color(30, 64, 80),
                    color(56, 189, 248),
                    theme.scale(16),
                );
                draw(
                    dc,
                    &theme.badge,
                    badge,
                    theme.semibold,
                    HOVER,
                    DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_END_ELLIPSIS,
                );
                for section in &theme.cards {
                    rounded(dc, section.rect, CARD, BORDER, theme.scale(12));
                    let mut title = section.rect;
                    title.left += theme.scale(20);
                    title.top += theme.scale(10);
                    title.bottom = title.top + theme.scale(27);
                    draw(
                        dc,
                        &section.title,
                        title,
                        theme.semibold,
                        TEXT,
                        DT_SINGLELINE,
                    );
                }
            }
        });
        let _ = EndPaint(hwnd, &ps);
    }
}
unsafe fn paint_item(item: &DRAWITEMSTRUCT) -> bool {
    unsafe {
        THEME.with(|theme| {
            let borrow = theme.borrow();
            let Some(theme) = borrow.as_ref() else {
                return false;
            };
            let id = item.hwndItem.0 as usize;
            if item.CtlType == ODT_COMBOBOX {
                fill(item.hDC, &item.rcItem, theme.input);
                if item.itemID == u32::MAX {
                    return true;
                }
                let len = SendMessageW(
                    item.hwndItem,
                    CB_GETLBTEXTLEN,
                    Some(WPARAM(item.itemID as usize)),
                    None,
                )
                .0;
                if len < 0 {
                    return true;
                }
                let mut buffer = vec![0u16; len as usize + 1];
                SendMessageW(
                    item.hwndItem,
                    CB_GETLBTEXT,
                    Some(WPARAM(item.itemID as usize)),
                    Some(LPARAM(buffer.as_mut_ptr() as isize)),
                );
                let selected = item.itemState.0 & ODS_SELECTED.0 != 0;
                if selected {
                    let brush = CreateSolidBrush(color(51, 65, 85));
                    fill(item.hDC, &item.rcItem, brush);
                    let _ = DeleteObject(HGDIOBJ(brush.0));
                }
                let mut r = item.rcItem;
                r.left += theme.scale(7);
                r.right -= theme.scale(7);
                draw(
                    item.hDC,
                    &String::from_utf16_lossy(&buffer[..len as usize]),
                    r,
                    theme.font,
                    TEXT,
                    DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
                );
                return true;
            }
            if !theme.buttons.contains(&id) && !theme.checks.contains_key(&id) {
                return false;
            }
            let pressed = item.itemState.0 & ODS_SELECTED.0 != 0;
            let disabled = item.itemState.0 & ODS_DISABLED.0 != 0;
            let hovered = theme.hovered == id;
            let rect = item.rcItem;
            let name = text(item.hwndItem);
            fill(item.hDC, &rect, theme.card);
            if let Some(checked) = theme.checks.get(&id) {
                let sz = theme.scale(19);
                let y = (rect.bottom + rect.top - sz) / 2;
                let box_rect = RECT {
                    left: rect.left + theme.scale(3),
                    top: y,
                    right: rect.left + theme.scale(3) + sz,
                    bottom: y + sz,
                };
                rounded(
                    item.hDC,
                    box_rect,
                    if *checked { ACCENT } else { INPUT },
                    if hovered { HOVER } else { BORDER },
                    theme.scale(6),
                );
                if *checked {
                    draw(
                        item.hDC,
                        "✓",
                        box_rect,
                        theme.semibold,
                        TEXT,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }
                let mut label = rect;
                label.left = box_rect.right + theme.scale(9);
                draw(
                    item.hDC,
                    &name,
                    label,
                    theme.font,
                    if disabled { MUTED } else { TEXT },
                    DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
            } else {
                let primary = item.CtlID == 1;
                let base = if disabled {
                    BORDER
                } else if primary && name.starts_with("Deten") {
                    if hovered {
                        color(248, 113, 113)
                    } else {
                        RED
                    }
                } else if primary {
                    if hovered {
                        HOVER
                    } else {
                        ACCENT
                    }
                } else if hovered {
                    color(71, 85, 105)
                } else {
                    BORDER
                };
                let base = if pressed { color(30, 64, 80) } else { base };
                let r = RECT {
                    left: rect.left + 1,
                    top: rect.top + 1,
                    right: rect.right - 1,
                    bottom: rect.bottom - 1,
                };
                rounded(
                    item.hDC,
                    r,
                    base,
                    if primary { base } else { color(71, 85, 105) },
                    theme.scale(9),
                );
                draw(
                    item.hDC,
                    &name,
                    r,
                    theme.semibold,
                    if disabled { MUTED } else { TEXT },
                    DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
                );
            }
            if item.itemState.0 & ODS_FOCUS.0 != 0 {
                let mut r = rect;
                r.left += 2;
                r.top += 2;
                r.right -= 2;
                r.bottom -= 2;
                let _ = DrawFocusRect(item.hDC, &r);
            }
            true
        })
    }
}
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                paint_launcher(hwnd);
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
                let brush = THEME.with(|theme| {
                    theme.borrow().as_ref().map(|theme| {
                        let dc = HDC(wp.0 as *mut _);
                        let id = lp.0 as usize;
                        let editor = msg == WM_CTLCOLOREDIT
                            || msg == WM_CTLCOLORLISTBOX
                            || theme.editors.contains(&id);
                        SetBkColor(dc, if editor { INPUT } else { CARD });
                        SetTextColor(
                            dc,
                            if editor || theme.accent_labels.contains(&id) {
                                TEXT
                            } else {
                                MUTED
                            },
                        );
                        if editor {
                            theme.input
                        } else {
                            theme.card
                        }
                    })
                });
                if let Some(brush) = brush {
                    LRESULT(brush.0 as isize)
                } else {
                    DefWindowProcW(hwnd, msg, wp, lp)
                }
            }
            WM_DRAWITEM if lp.0 != 0 => {
                if paint_item(&*(lp.0 as *const DRAWITEMSTRUCT)) {
                    LRESULT(1)
                } else {
                    DefWindowProcW(hwnd, msg, wp, lp)
                }
            }
            WM_COMMAND if (wp.0 >> 16) == 0 => {
                let toggled = THEME.with(|theme| {
                    if let Some(theme) = theme.borrow_mut().as_mut() {
                        if let Some(value) = theme.checks.get_mut(&(lp.0 as usize)) {
                            *value = !*value;
                            return true;
                        }
                    }
                    false
                });
                if toggled {
                    let _ = InvalidateRect(Some(HWND(lp.0 as *mut _)), None, false);
                } else if wp.0 as u16 != 0 {
                    EVENTS.with(|events| events.borrow_mut().push(wp.0 as u16));
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                EVENTS.with(|events| events.borrow_mut().push(CLOSE));
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
pub struct Window {
    pub hwnd: HWND,
    font: HFONT,
    instance: HINSTANCE,
    dpi: u32,
}
impl Window {
    pub fn new(title: &str, width: i32, height: i32) -> Result<Self> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("VikingoLauncher"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(windows::core::Error::from_thread());
            }
            let title = wide(title);
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("VikingoLauncher"),
                PCWSTR(title.as_ptr()),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                width,
                height,
                None,
                None,
                Some(instance),
                None,
            )?;
            let mut monitor = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = GetMonitorInfoW(
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            );
            let native_dpi = GetDpiForWindow(hwnd).max(96);
            let work = monitor.rcWork;
            let mut dpi = native_dpi; // On small displays fit the complete launcher into the work area.
            if work.bottom > work.top {
                let max_dpi = ((work.bottom - work.top - 45) * 96 / height).max(70) as u32;
                dpi = dpi.min(max_dpi);
            }
            let mut r = RECT {
                left: 0,
                top: 0,
                right: width * dpi as i32 / 96,
                bottom: height * dpi as i32 / 96,
            };
            let _ = AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), native_dpi);
            let (outer_w, outer_h) = (r.right - r.left, r.bottom - r.top);
            let _ = SetWindowPos(
                hwnd,
                None,
                work.left + (work.right - work.left - outer_w) / 2,
                work.top + (work.bottom - work.top - outer_h) / 2,
                outer_w,
                outer_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let dark = 1i32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark as *const i32).cast(),
                4,
            );
            let normal = font(dpi, 17, FW_NORMAL.0 as i32, w!("Segoe UI"));
            let theme = Theme {
                dpi,
                font: normal,
                semibold: font(dpi, 17, FW_SEMIBOLD.0 as i32, w!("Segoe UI Semibold")),
                brand: font(dpi, 31, FW_BOLD.0 as i32, w!("Segoe UI")),
                mono: font(dpi, 13, FW_NORMAL.0 as i32, w!("Consolas")),
                bg: CreateSolidBrush(BG),
                card: CreateSolidBrush(CARD),
                input: CreateSolidBrush(INPUT),
                cards: Vec::new(),
                badge: "LISTO".into(),
                buttons: HashSet::new(),
                checks: HashMap::new(),
                editors: HashSet::new(),
                accent_labels: HashSet::new(),
                hovered: 0,
            };
            THEME.with(|state| *state.borrow_mut() = Some(theme));
            Ok(Self {
                hwnd,
                font: normal,
                instance,
                dpi,
            })
        }
    }
    fn sc(&self, n: i32) -> i32 {
        n * self.dpi as i32 / 96
    }
    pub fn card(&self, title: &str, x: i32, y: i32, width: i32, height: i32) {
        THEME.with(|theme| {
            let mut theme = theme.borrow_mut();
            if let Some(theme) = theme.as_mut() {
                let rect = theme.rect(x, y, width, height);
                theme.cards.push(Card {
                    rect,
                    title: title.into(),
                });
            }
        });
    }
    pub fn badge(&self, value: &str) {
        let changed = THEME.with(|theme| {
            let mut theme = theme.borrow_mut();
            if let Some(theme) = theme.as_mut() {
                if theme.badge != value {
                    theme.badge = value.into();
                    return true;
                }
            }
            false
        });
        if changed {
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
            }
        }
    }
    fn control(
        &self,
        class: PCWSTR,
        text: &str,
        id: u16,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        style: WINDOW_STYLE,
        edge: bool,
    ) -> Result<HWND> {
        unsafe {
            let text = wide(text);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                PCWSTR(text.as_ptr()),
                WS_CHILD | WS_VISIBLE | style | if edge { WS_BORDER } else { WINDOW_STYLE(0) },
                self.sc(x),
                self.sc(y),
                self.sc(width),
                self.sc(height),
                Some(self.hwnd),
                Some(HMENU(id as usize as *mut _)),
                Some(self.instance),
                None,
            )?;
            if edge {
                let _ = SetWindowTheme(hwnd, w!("DarkMode_Explorer"), None);
            }
            SendMessageW(
                hwnd,
                WM_SETFONT,
                Some(WPARAM(self.font.0 as usize)),
                Some(LPARAM(1)),
            );
            Ok(hwnd)
        }
    }
    pub fn label(&self, text: &str, x: i32, y: i32, width: i32, height: i32) -> Result<HWND> {
        self.control(
            w!("STATIC"),
            text,
            0,
            x,
            y,
            width,
            height,
            WINDOW_STYLE(0),
            false,
        )
    }
    #[allow(dead_code)]
    pub fn accent_label(
        &self,
        text: &str,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    ) -> Result<HWND> {
        let hwnd = self.label(text, x, y, width, height)?;
        THEME.with(|theme| {
            if let Some(t) = theme.borrow_mut().as_mut() {
                t.accent_labels.insert(hwnd.0 as usize);
                unsafe {
                    SendMessageW(hwnd, WM_SETFONT, Some(WPARAM(t.semibold.0 as usize)), None);
                }
            }
        });
        Ok(hwnd)
    }
    pub fn field(&self, label: &str, value: &str, y: i32) -> Result<HWND> {
        self.label(label, 44, y + 4, 210, 27)?;
        self.control(
            w!("EDIT"),
            value,
            0,
            265,
            y,
            355,
            30,
            WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            true,
        )
    }
    pub fn combo(&self, label: &str, values: &[String], selected: usize, y: i32) -> Result<HWND> {
        self.label(label, 44, y + 4, 210, 27)?;
        let hwnd = self.control(
            w!("COMBOBOX"),
            "",
            0,
            265,
            y,
            355,
            190,
            WS_TABSTOP
                | WS_VSCROLL
                | WINDOW_STYLE((CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED | CBS_HASSTRINGS) as u32),
            true,
        )?;
        unsafe {
            SendMessageW(
                hwnd,
                CB_SETITEMHEIGHT,
                Some(WPARAM(usize::MAX)),
                Some(LPARAM(self.sc(26) as isize)),
            );
            SendMessageW(
                hwnd,
                CB_SETITEMHEIGHT,
                Some(WPARAM(0)),
                Some(LPARAM(self.sc(27) as isize)),
            );
            for value in values {
                let value = wide(value);
                SendMessageW(
                    hwnd,
                    CB_ADDSTRING,
                    None,
                    Some(LPARAM(value.as_ptr() as isize)),
                );
            }
            SendMessageW(
                hwnd,
                CB_SETCURSEL,
                Some(WPARAM(selected.min(values.len().saturating_sub(1)))),
                None,
            );
        }
        Ok(hwnd)
    }
    pub fn checkbox(&self, text: &str, checked: bool, x: i32, y: i32) -> Result<HWND> {
        let hwnd = self.control(
            w!("BUTTON"),
            text,
            0,
            x,
            y,
            274,
            30,
            WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            false,
        )?;
        THEME.with(|theme| {
            if let Some(theme) = theme.borrow_mut().as_mut() {
                theme.checks.insert(hwnd.0 as usize, checked);
            }
        });
        Ok(hwnd)
    }
    pub fn button(&self, text: &str, id: u16, x: i32, y: i32, width: i32) -> Result<HWND> {
        let hwnd = self.control(
            w!("BUTTON"),
            text,
            id,
            x,
            y,
            width,
            42,
            WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            false,
        )?;
        THEME.with(|theme| {
            if let Some(theme) = theme.borrow_mut().as_mut() {
                theme.buttons.insert(hwnd.0 as usize);
            }
        });
        Ok(hwnd)
    }
    #[allow(dead_code)]
    pub fn status(&self, y: i32, height: i32) -> Result<HWND> {
        let hwnd = self.control(
            w!("EDIT"),
            "Listo",
            0,
            20,
            y,
            640,
            height,
            WS_VSCROLL | WINDOW_STYLE((ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32),
            true,
        )?;
        THEME.with(|theme| {
            if let Some(t) = theme.borrow_mut().as_mut() {
                t.editors.insert(hwnd.0 as usize);
                unsafe {
                    SendMessageW(hwnd, WM_SETFONT, Some(WPARAM(t.mono.0 as usize)), None);
                }
            }
        });
        Ok(hwnd)
    }
    pub fn show(&self, visible: bool) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if visible { SW_SHOW } else { SW_HIDE });
        }
    }
    pub fn pump(&self) -> Vec<u16> {
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    EVENTS.with(|events| events.borrow_mut().push(CLOSE));
                    continue;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            let mut point = POINT::default();
            if GetCursorPos(&mut point).is_ok() {
                let hovered = WindowFromPoint(point).0 as usize;
                let changed = THEME.with(|theme| {
                    let mut theme = theme.borrow_mut();
                    let t = theme.as_mut()?;
                    let old = t.hovered;
                    let current = if t.buttons.contains(&hovered) || t.checks.contains_key(&hovered)
                    {
                        hovered
                    } else {
                        0
                    };
                    t.hovered = current;
                    if old != current {
                        Some((old, current))
                    } else {
                        None
                    }
                });
                if let Some((old, new)) = changed {
                    for id in [old, new] {
                        if id != 0 {
                            let _ = InvalidateRect(Some(HWND(id as *mut _)), None, false);
                        }
                    }
                }
            }
        }
        EVENTS.with(|events| std::mem::take(&mut *events.borrow_mut()))
    }
    pub fn alert(&self, message: &str) {
        let message = wide(message);
        unsafe {
            MessageBoxW(
                Some(self.hwnd),
                PCWSTR(message.as_ptr()),
                w!("VikingoStream"),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
        THEME.with(|theme| {
            theme.borrow_mut().take();
        });
    }
}
pub fn text(hwnd: HWND) -> String {
    unsafe {
        let mut value = vec![0u16; (GetWindowTextLengthW(hwnd).max(0) + 1) as usize];
        let count = GetWindowTextW(hwnd, &mut value);
        String::from_utf16_lossy(&value[..count.max(0) as usize])
    }
}
#[allow(dead_code)]
pub fn set_text(hwnd: HWND, text: &str) {
    let value = wide(text);
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(value.as_ptr()));
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}
pub fn checked(hwnd: HWND) -> bool {
    THEME.with(|theme| {
        theme
            .borrow()
            .as_ref()
            .and_then(|t| t.checks.get(&(hwnd.0 as usize)).copied())
            .unwrap_or(false)
    })
}
pub fn combo_index(hwnd: HWND) -> usize {
    unsafe { SendMessageW(hwnd, CB_GETCURSEL, None, None).0.max(0) as usize }
}
pub struct Session {
    pub child: Child,
    rx: mpsc::Receiver<String>,
    pub lines: Vec<String>,
}
impl Session {
    pub fn spawn(args: &[String]) -> io::Result<Self> {
        let mut child = Command::new(std::env::current_exe()?)
            .args(args)
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let (tx, rx) = mpsc::channel();
        let out = child.stdout.take().unwrap();
        let err = child.stderr.take().unwrap();
        let tx2 = tx.clone();
        thread::spawn(move || {
            for line in BufReader::new(out)
                .lines()
                .map_while(std::result::Result::ok)
            {
                let _ = tx.send(line);
            }
        });
        thread::spawn(move || {
            for line in BufReader::new(err)
                .lines()
                .map_while(std::result::Result::ok)
            {
                let _ = tx2.send(line);
            }
        });
        Ok(Self {
            child,
            rx,
            lines: Vec::new(),
        })
    }
    pub fn drain(&mut self) -> bool {
        let mut changed = false;
        while let Ok(line) = self.rx.try_recv() {
            self.lines.push(line);
            if self.lines.len() > 25 {
                self.lines.remove(0);
            }
            changed = true;
        }
        changed
    }
    #[allow(dead_code)]
    pub fn command(&mut self, command: &str) -> io::Result<()> {
        let stdin = self
            .child
            .stdin
            .as_mut()
            .ok_or_else(|| io::Error::other("Host detenido"))?;
        writeln!(stdin, "{command}")?;
        stdin.flush()
    }
    #[allow(dead_code)]
    pub fn request_stop(&mut self) {
        if let Some(mut stdin) = self.child.stdin.take() {
            let _ = stdin.write_all(b"STOP\n");
            let _ = stdin.flush();
        }
    }
}

pub(crate) fn local_ips() -> Vec<std::net::Ipv4Addr> {
    use std::net::Ipv4Addr;
    use windows::Win32::{
        NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
        Networking::WinSock::{AF_INET, SOCKADDR_IN},
    };
    unsafe {
        let mut size = 0u32;
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let _ = GetAdaptersAddresses(AF_INET.0 as u32, flags, None, None, &mut size);
        if size == 0 {
            return Vec::new();
        }
        let mut storage = vec![0usize; (size as usize).div_ceil(std::mem::size_of::<usize>())];
        let mut adapter = storage.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        if GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(adapter), &mut size) != 0 {
            return Vec::new();
        }
        let mut result = Vec::new();
        while !adapter.is_null() {
            let a = &*adapter;
            if a.OperStatus == IfOperStatusUp {
                let mut address = a.FirstUnicastAddress;
                while !address.is_null() {
                    let unicast = &*address;
                    let raw = unicast.Address.lpSockaddr;
                    if !raw.is_null() && (*raw).sa_family == AF_INET {
                        let ip = Ipv4Addr::from(
                            (*raw.cast::<SOCKADDR_IN>())
                                .sin_addr
                                .S_un
                                .S_addr
                                .to_ne_bytes(),
                        );
                        if !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() {
                            result.push(ip);
                        }
                    }
                    address = unicast.Next;
                }
            }
            adapter = a.Next;
        }
        result.sort_by_key(|ip| (!ip.is_private(), ip.octets()));
        result.dedup();
        result
    }
}
