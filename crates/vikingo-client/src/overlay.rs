use std::time::{Duration, Instant};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
};
const ANDROID_BUTTONS: [(&str, &str, u8); 9] = [
    ("+", "Vol +", 5),
    ("−", "Vol −", 6),
    ("▤", "Notif", 4),
    ("‹", "Atrás", 1),
    ("⌂", "Inicio", 2),
    ("▣", "Apps", 3),
    ("P", "Pegar", 8),
    ("↻", "Rotar", 11),
    ("▰", "Bloquear", 7),
];
fn hit_button(x: i32, y: i32, w: i32, h: i32) -> Option<usize> {
    if x < 2 || x >= w - 2 || y < 2 || y >= h - 2 || h <= 4 {
        return None;
    }
    let n = ANDROID_BUTTONS.len() as i32;
    (0..ANDROID_BUTTONS.len()).find(|&i| y < 2 + (h - 4) * (i as i32 + 1) / n)
}
pub fn fit_video(
    w: u32,
    h: u32,
    fw: u32,
    fh: u32,
    bar: u32,
) -> vikingo_proto::settings::AspectRect {
    let fit = vikingo_proto::settings::fit_aspect(w, h, fw, fh);
    if w - fit.left - fit.width >= bar {
        fit
    } else {
        vikingo_proto::settings::fit_aspect(w.saturating_sub(bar).max(1), h, fw, fh)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn android_buttons_and_fit() {
        let n = ANDROID_BUTTONS.len() as i32;
        let h = 400;
        let step = (h - 4) / n;
        for (i, action) in [5, 6, 4, 1, 2, 3, 8, 11, 7].into_iter().enumerate() {
            assert_eq!(
                hit_button(20, 2 + step * i as i32 + step / 2, 52, h)
                    .map(|idx| ANDROID_BUTTONS[idx].2),
                Some(action)
            );
        }
        assert_eq!(hit_button(52, 20, 52, h), None);
        assert_eq!(
            fit_video(1920, 1080, 450, 1000, 56),
            fit_video(1920, 1080, 450, 1000, 0)
        );
        let fit = fit_video(500, 800, 500, 800, 56);
        assert!(fit.left + fit.width <= 444);
    }
}
fn color(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Toast,
    Help,
    Hud,
    Android,
}
struct Paint {
    kind: Kind,
    text: String,
    font: HFONT,
    secondary: HFONT,
    hover: Option<usize>,
}
struct Panel {
    hwnd: HWND,
    paint: Box<Paint>,
    position: Option<(i32, i32, i32, i32)>,
    visible: bool,
}
impl Panel {
    fn new(owner: HWND, kind: Kind) -> Result<Self> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | if kind == Kind::Android {
                        WINDOW_EX_STYLE(0)
                    } else {
                        WS_EX_TRANSPARENT
                    },
                w!("VikingoOverlay"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                Some(owner),
                None,
                Some(instance),
                None,
            )?;
            let dpi = GetDpiForWindow(owner).max(96);
            let font = CreateFontW(
                -((17 * dpi / 96) as i32),
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH.0 as u32,
                w!("Segoe UI Semibold"),
            );
            let secondary = CreateFontW(
                -(((if kind == Kind::Android { 11 } else { 15 }) * dpi / 96) as i32),
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH.0 as u32,
                w!("Segoe UI"),
            );
            let mut paint = Box::new(Paint {
                kind,
                text: String::new(),
                font,
                secondary,
                hover: None,
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *paint as *mut Paint) as isize);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 238, LWA_ALPHA);
            Ok(Self {
                hwnd,
                paint,
                position: None,
                visible: false,
            })
        }
    }
    fn text(&mut self, text: String) {
        if self.paint.text != text {
            self.paint.text = text;
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
            }
        }
    }
    fn place(&mut self, position: (i32, i32, i32, i32), show: bool) {
        unsafe {
            if self.position != Some(position) {
                let (x, y, w, h) = position;
                if self.position.map(|(_, _, w, h)| (w, h)) != Some((w, h)) {
                    let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, 16, 16);
                    if SetWindowRgn(self.hwnd, Some(region), true) == 0 {
                        let _ = DeleteObject(HGDIOBJ(region.0));
                    }
                }
                let _ = SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
                self.position = Some(position);
            }
            if self.visible != show {
                let _ = ShowWindow(self.hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
                self.visible = show;
            }
        }
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = DeleteObject(HGDIOBJ(self.paint.font.0));
            let _ = DeleteObject(HGDIOBJ(self.paint.secondary.0));
        }
    }
}
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => {
                let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Paint;
                LRESULT(if state.as_ref().is_some_and(|s| s.kind == Kind::Android) {
                    HTCLIENT as isize
                } else {
                    HTTRANSPARENT as isize
                })
            }
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(None, IDC_ARROW).ok());
                LRESULT(1)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Paint;
                if let Some(state) = state.as_ref() {
                    let mut r = RECT::default();
                    let _ = GetClientRect(hwnd, &mut r);
                    let brush = CreateSolidBrush(if state.kind == Kind::Android {
                        color(22, 25, 34)
                    } else {
                        color(15, 23, 42)
                    });
                    let pen = CreatePen(
                        PS_SOLID,
                        1,
                        if state.kind == Kind::Android {
                            color(43, 49, 64)
                        } else if state.kind == Kind::Help {
                            color(56, 189, 248)
                        } else {
                            color(71, 85, 105)
                        },
                    );
                    let old_brush = SelectObject(dc, HGDIOBJ(brush.0));
                    let old_pen = SelectObject(dc, HGDIOBJ(pen.0));
                    let _ = RoundRect(dc, 0, 0, r.right, r.bottom, 16, 16);
                    SelectObject(dc, old_brush);
                    SelectObject(dc, old_pen);
                    let _ = DeleteObject(HGDIOBJ(brush.0));
                    let _ = DeleteObject(HGDIOBJ(pen.0));
                    SetBkMode(dc, TRANSPARENT);
                    let old_font = SelectObject(dc, HGDIOBJ(state.font.0));
                    let dpi = GetDpiForWindow(hwnd).max(96) as i32;
                    let scale = |x| x * dpi / 96;
                    if state.kind == Kind::Android {
                        SetTextColor(dc, color(240, 243, 248));
                        for (i, (icon, label, _)) in ANDROID_BUTTONS.iter().enumerate() {
                            let mut bounds = RECT {
                                left: 2,
                                right: r.right - 2,
                                top: 2 + (r.bottom - 4) * i as i32 / ANDROID_BUTTONS.len() as i32,
                                bottom: 2
                                    + (r.bottom - 4) * (i as i32 + 1)
                                        / ANDROID_BUTTONS.len() as i32,
                            };
                            if state.hover == Some(i) {
                                let brush = CreateSolidBrush(color(47, 129, 247));
                                FillRect(dc, &bounds, brush);
                                let _ = DeleteObject(HGDIOBJ(brush.0));
                            }
                            let mid = (bounds.top + bounds.bottom) / 2;
                            let mut icon_bounds = RECT {
                                bottom: mid + 1,
                                ..bounds
                            };
                            SelectObject(dc, HGDIOBJ(state.font.0));
                            DrawTextW(
                                dc,
                                &mut wide(icon),
                                &mut icon_bounds,
                                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                            );
                            bounds.top = mid;
                            SelectObject(dc, HGDIOBJ(state.secondary.0));
                            DrawTextW(
                                dc,
                                &mut wide(label),
                                &mut bounds,
                                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                            );
                        }
                    } else if state.kind == Kind::Toast {
                        SetTextColor(dc, color(248, 250, 252));
                        let mut text = wide(&state.text);
                        let mut bounds = RECT {
                            left: scale(12),
                            top: 0,
                            right: r.right - scale(12),
                            bottom: r.bottom,
                        };
                        DrawTextW(
                            dc,
                            &mut text,
                            &mut bounds,
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                        );
                    } else {
                        for (index, line) in state.text.lines().enumerate() {
                            let step = if state.kind == Kind::Help {
                                scale(34)
                            } else {
                                scale(27)
                            };
                            let mut bounds = RECT {
                                left: scale(16),
                                top: scale(9) + index as i32 * step,
                                right: r.right - scale(12),
                                bottom: r.bottom,
                            };
                            let font = if index == 0 {
                                state.font
                            } else {
                                state.secondary
                            };
                            SelectObject(dc, HGDIOBJ(font.0));
                            SetTextColor(
                                dc,
                                if state.kind == Kind::Hud && index == 0 && line.contains("[BUENA]")
                                {
                                    color(74, 222, 128)
                                } else if state.kind == Kind::Hud
                                    && index == 0
                                    && line.contains("[MEDIA]")
                                {
                                    color(250, 204, 21)
                                } else if state.kind == Kind::Hud
                                    && index == 0
                                    && line.contains("[DEBIL]")
                                {
                                    color(248, 113, 113)
                                } else if index == 0 || state.kind == Kind::Hud && index == 1 {
                                    color(56, 189, 248)
                                } else {
                                    color(248, 250, 252)
                                },
                            );
                            DrawTextW(
                                dc,
                                &mut wide(line),
                                &mut bounds,
                                DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                            );
                        }
                    }
                    SelectObject(dc, old_font);
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
pub struct Overlays {
    toast: Panel,
    help: Panel,
    hud: Panel,
    android: Panel,
    pub android_visible: bool,
    until: Option<Instant>,
    pub help_visible: bool,
    pub hud_visible: bool,
    metrics: String,
    transport: String,
}
impl Overlays {
    pub fn new(owner: HWND) -> Result<Self> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: w!("VikingoOverlay"),
                ..Default::default()
            };
            let _ = RegisterClassW(&class);
            Ok(Self {
                toast: Panel::new(owner, Kind::Toast)?,
                help: Panel::new(owner, Kind::Help)?,
                hud: Panel::new(owner, Kind::Hud)?,
                android: Panel::new(owner, Kind::Android)?,
                android_visible: false,
                until: None,
                help_visible: false,
                hud_visible: false,
                metrics: "Esperando datos...".into(),
                transport: "LAN".into(),
            })
        }
    }
    pub fn bar_width(&self, owner: HWND) -> u32 {
        if self.android_visible {
            (56 * unsafe { GetDpiForWindow(owner) }.max(96)) / 96
        } else {
            0
        }
    }
    pub fn android_message(&self, msg: &MSG) -> Option<Option<u8>> {
        if msg.hwnd != self.android.hwnd {
            return None;
        }
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(self.android.hwnd, &mut r);
        }
        let x = msg.lParam.0 as u16 as i16 as i32;
        let y = (msg.lParam.0 >> 16) as u16 as i16 as i32;
        Some(
            if msg.message == WM_LBUTTONDOWN || msg.message == WM_LBUTTONDBLCLK {
                hit_button(x, y, r.right, r.bottom).map(|i| ANDROID_BUTTONS[i].2)
            } else {
                None
            },
        )
    }
    pub fn toast(&mut self, text: &str, duration: Duration) {
        self.toast.text(text.into());
        self.until = Some(Instant::now() + duration);
    }
    pub fn set_transport(&mut self, transport: &str) {
        self.transport = transport.into();
    }
    pub fn metrics(&mut self, text: &str) {
        if self.metrics != text {
            self.metrics = text.to_string();
        }
    }
    pub fn update(
        &mut self,
        owner: HWND,
        vsync: bool,
        immersion: bool,
        relative: bool,
        gamepad: bool,
        fullscreen: bool,
    ) {
        unsafe {
            let mut rect = RECT::default();
            if GetClientRect(owner, &mut rect).is_err() {
                return;
            }
            let mut origin = POINT::default();
            let _ = ClientToScreen(owner, &mut origin);
            let (w, h) = (rect.right, rect.bottom);
            let dpi = GetDpiForWindow(owner).max(96) as i32;
            let scale = |n| n * dpi / 96;
            let active = GetForegroundWindow() == owner && !IsIconic(owner).as_bool();
            let on = |state| if state { "ON" } else { "OFF" };
            let toast_w = scale(640).min(w.saturating_sub(scale(20))).max(1);
            let toast_h = scale(44);
            self.toast.place(
                (
                    origin.x + (w - toast_w) / 2,
                    origin.y + scale(18),
                    toast_w,
                    toast_h,
                ),
                active && self.until.is_some_and(|until| Instant::now() < until),
            );
            let help_w = scale(660).min(w.saturating_sub(scale(20))).max(1);
            let help_h = scale(286).min(h).max(1);
            let bar_w = scale(52).min(w).max(1);
            let bar_h = scale(400).min(h).max(1);
            let bar_x = origin.x + w - bar_w - scale(4);
            let bar_y = origin.y + (h - bar_h) / 2;
            self.android
                .place((bar_x, bar_y, bar_w, bar_h), active && self.android_visible);
            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            let hover = if active && self.android_visible {
                hit_button(cursor.x - bar_x, cursor.y - bar_y, bar_w, bar_h)
            } else {
                None
            };
            if self.android.paint.hover != hover {
                self.android.paint.hover = hover;
                let _ = InvalidateRect(Some(self.android.hwnd), None, false);
            }
            if self.help_visible {
                self.help.text(format!("ATAJOS DE VIKINGOSTREAM\nF11 / Alt+Enter      Pantalla completa [{}]\nShift+F2             Mouse de juego [{}]\nShift+F3              Modo Inmersion [{}]\nShift+F4             HUD de rendimiento [{}]\nShift+F1             Mostrar / ocultar ayuda\nShift+F5             Barra Android\nShift+F6             Cambiar monitor\nShift+F12             Desconectar sesion",on(fullscreen),on(relative),on(immersion),on(self.hud_visible)));
            }
            self.help.place(
                (
                    origin.x + (w - help_w) / 2,
                    origin.y + (h - help_h) / 2,
                    help_w,
                    help_h,
                ),
                active && self.help_visible,
            );
            let hud_w = scale(680).min(w.saturating_sub(scale(20))).max(1);
            let hud_h = scale(67);
            if self.hud_visible {
                self.hud.text(format!(
                    "{}\n[{}]  [VSYNC {}]  [INM {}]  [GAME {}]  [PAD {}]",
                    self.metrics,
                    self.transport,
                    on(vsync),
                    on(immersion),
                    on(relative),
                    on(gamepad)
                ));
            }
            self.hud.place(
                (origin.x + scale(12), origin.y + scale(12), hud_w, hud_h),
                active && self.hud_visible,
            );
        }
    }
}
