use crate::{
    decoder::DecodedFrame,
    input::{message_shortcut, Shortcut},
    overlay::Overlays,
};
use std::{cell::Cell, collections::HashSet, time::Duration};
use windows::{
    core::{s, w, Error, Interface, Result, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::{
            Direct3D::{Fxc::*, *},
            Direct3D11::*,
            Dxgi::{Common::*, *},
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

pub fn create_device() -> Result<ID3D11Device> {
    unsafe {
        let mut device = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
        let device = device.unwrap();
        device.cast::<IDXGIDevice1>()?.SetMaximumFrameLatency(1)?;
        let multithread: ID3D11Multithread = device.GetImmediateContext()?.cast()?;
        let _ = multithread.SetMultithreadProtected(true);
        Ok(device)
    }
}
const SHADER: &str = r#"
struct V { float4 pos: SV_Position; float2 uv: TEXCOORD0; };
V vs(uint i: SV_VertexID) {
    V o; o.uv=float2((i<<1)&2,i&2); o.pos=float4(o.uv*float2(2,-2)+float2(-1,1),0,1); return o;
}
Texture2D<float> texY:register(t0);
Texture2D<float2> texUV:register(t1);
SamplerState samp:register(s0);
cbuffer VideoCrop:register(b0) { float2 uv_scale; float2 texel_size; };
float4 ps(V v):SV_Target {
    float2 coords=v.uv*uv_scale;
    float2 y_coords=clamp(coords,texel_size*0.5,uv_scale-texel_size*0.5);
    float2 uv_coords=clamp(coords,texel_size,uv_scale-texel_size);
    float y=(texY.Sample(samp,y_coords)-16.0/255.0)*1.16438356;
    float2 uv=texUV.Sample(samp,uv_coords)-128.0/255.0;
    return float4(saturate(float3(y+1.792741*uv.y,y-0.213249*uv.x-0.532909*uv.y,y+2.112402*uv.x)),1);
}
"#;
thread_local! {
    static HOST_CURSOR:Cell<u8>=const{Cell::new(1)};
    static RELATIVE_CURSOR:Cell<bool>=const{Cell::new(false)};
}
unsafe fn apply_cursor() {
    unsafe {
        let kind = HOST_CURSOR.with(|cursor| cursor.get());
        let ids = [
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
        ];
        let cursor = if kind == 0 {
            None
        } else {
            LoadCursorW(None, ids[(kind - 1).min(12) as usize]).ok()
        };
        SetCursor(cursor);
    }
}
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                LRESULT(0)
            }
            WM_SETCURSOR
                if (lp.0 as u16) as u32 == HTCLIENT && !RELATIVE_CURSOR.with(|mode| mode.get()) =>
            {
                apply_cursor();
                LRESULT(1)
            }
            WM_KILLFOCUS => {
                crate::input::remove_immersion_hook();
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
struct Planes {
    y: ID3D11Texture2D,
    uv: ID3D11Texture2D,
    views: [Option<ID3D11ShaderResourceView>; 2],
    size: (u32, u32),
}
struct HwNv12 {
    texture: ID3D11Texture2D,
    views: [Option<ID3D11ShaderResourceView>; 2],
}
pub struct Renderer {
    hwnd: HWND,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap: IDXGISwapChain1,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    crop_buffer: ID3D11Buffer,
    hw_nv12: Option<HwNv12>,
    hw_size: Option<(u32, u32)>,
    hw_path_logged: bool,
    planes: Option<Planes>,
    target: Option<ID3D11RenderTargetView>,
    processor: Option<(
        ID3D11VideoProcessorEnumerator,
        ID3D11VideoProcessor,
        (u32, u32, u32, u32),
    )>,
    size: (u32, u32),
    video_size: (u32, u32),
    fullscreen: Option<RECT>,
    overlays: Overlays,
    android_host: bool,
    gamepad: bool,
    local_keys: HashSet<usize>,
    relative: bool,
    immersion: bool,
    swap_flags: DXGI_SWAP_CHAIN_FLAG,
    present_flags: DXGI_PRESENT,
    vsync: bool,
}
impl Renderer {
    pub fn new(device: ID3D11Device, vsync: bool) -> Result<Self> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: w!("VikingoStreamWindow"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(Error::from_thread());
            }
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("VikingoStreamWindow"),
                w!("VikingoStream"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                1280,
                720,
                None,
                None,
                Some(instance),
                None,
            )?;
            let overlays = Overlays::new(hwnd)?;
            let context = device.GetImmediateContext()?;
            let dxgi: IDXGIDevice = device.cast()?;
            let adapter = dxgi.GetAdapter()?;
            let factory: IDXGIFactory2 = adapter.GetParent()?;
            let mut tearing = windows::core::BOOL::default();
            let allow_tearing = !vsync
                && factory
                    .cast::<IDXGIFactory5>()
                    .and_then(|factory| {
                        factory.CheckFeatureSupport(
                            DXGI_FEATURE_PRESENT_ALLOW_TEARING,
                            (&mut tearing as *mut windows::core::BOOL).cast(),
                            std::mem::size_of_val(&tearing) as u32,
                        )
                    })
                    .is_ok()
                && tearing.as_bool();
            let swap_flags = if allow_tearing {
                DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING
            } else {
                DXGI_SWAP_CHAIN_FLAG(0)
            };
            let present_flags = if allow_tearing {
                DXGI_PRESENT_ALLOW_TEARING
            } else {
                DXGI_PRESENT(0)
            };
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: 0,
                Height: 0,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Flags: swap_flags.0 as u32,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let swap = factory.CreateSwapChainForHwnd(&device, hwnd, &desc, None, None)?;
            factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)?;
            let mut vs_blob = None;
            let mut ps_blob = None;
            D3DCompile(
                SHADER.as_ptr().cast(),
                SHADER.len(),
                None,
                None,
                None,
                s!("vs"),
                s!("vs_4_0"),
                0,
                0,
                &mut vs_blob,
                None,
            )?;
            D3DCompile(
                SHADER.as_ptr().cast(),
                SHADER.len(),
                None,
                None,
                None,
                s!("ps"),
                s!("ps_4_0"),
                0,
                0,
                &mut ps_blob,
                None,
            )?;
            let vs_blob = vs_blob.unwrap();
            let ps_blob = ps_blob.unwrap();
            let mut vs = None;
            let mut ps = None;
            device.CreateVertexShader(
                std::slice::from_raw_parts(
                    vs_blob.GetBufferPointer().cast(),
                    vs_blob.GetBufferSize(),
                ),
                None,
                Some(&mut vs),
            )?;
            device.CreatePixelShader(
                std::slice::from_raw_parts(
                    ps_blob.GetBufferPointer().cast(),
                    ps_blob.GetBufferSize(),
                ),
                None,
                Some(&mut ps),
            )?;
            let mut sampler = None;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
            let mut crop_buffer = None;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: 16,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut crop_buffer),
            )?;
            let current = swap.GetDesc1()?;
            Ok(Self {
                hwnd,
                device,
                context,
                swap,
                vs: vs.unwrap(),
                ps: ps.unwrap(),
                sampler: sampler.unwrap(),
                crop_buffer: crop_buffer.unwrap(),
                hw_nv12: None,
                hw_size: None,
                hw_path_logged: false,
                planes: None,
                target: None,
                processor: None,
                size: (current.Width, current.Height),
                fullscreen: None,
                overlays,
                android_host: false,
                gamepad: false,
                local_keys: HashSet::new(),
                relative: false,
                immersion: false,
                video_size: (16, 9),
                swap_flags,
                present_flags,
                vsync,
            })
        }
    }
    pub fn pump_messages(&mut self, mut input: Option<&mut crate::input::InputCapture>) -> bool {
        unsafe {
            if let Some(input) = input.as_deref_mut() {
                input.focus(self.hwnd);
                self.update_modes(input);
            } else {
                RELATIVE_CURSOR.with(|mode| mode.set(false));
            }
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    return false;
                }
                if let Some(action) = self.overlays.android_message(&message) {
                    if let (Some(action), Some(input)) = (action, input.as_deref_mut()) {
                        input.release();
                        if self.android_host {
                            input.android_action(action);
                        }
                    }
                    DispatchMessageW(&message);
                    continue;
                }
                if message.message == WM_KILLFOCUS {
                    self.local_keys.clear();
                }
                if matches!(message.message, WM_KEYUP | WM_SYSKEYUP)
                    && self.local_keys.remove(&message.wParam.0)
                {
                    continue;
                }
                if matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN) {
                    if self.local_keys.contains(&message.wParam.0) {
                        continue;
                    }
                    if let Some(shortcut) = message_shortcut(&message) {
                        self.local_keys.insert(message.wParam.0);
                        match shortcut {
                            Shortcut::Fullscreen => self.toggle_fullscreen(),
                            Shortcut::Help => {
                                self.overlays.help_visible = !self.overlays.help_visible
                            }
                            Shortcut::Hud => {
                                self.overlays.hud_visible = !self.overlays.hud_visible;
                                self.notify(if self.overlays.hud_visible {
                                    "HUD de rendimiento: ACTIVADO"
                                } else {
                                    "HUD de rendimiento: DESACTIVADO"
                                });
                            }
                            Shortcut::AndroidBar => {
                                self.overlays.android_visible = !self.overlays.android_visible;
                                if let Some(input) = input.as_deref_mut() {
                                    input.release();
                                    self.update_modes(input);
                                }
                            }
                            Shortcut::SwitchMonitor => {
                                if let Some(input) = input.as_deref() {
                                    input.switch_monitor();
                                }
                            }
                            Shortcut::Disconnect => return false,
                            Shortcut::Mouse | Shortcut::Immersion => {
                                if shortcut == Shortcut::Mouse && self.overlays.android_visible {
                                    self.overlays.android_visible = false;
                                }
                                if let Some(input) = input.as_deref_mut() {
                                    if !input.message(
                                        self.hwnd,
                                        &message,
                                        self.video_size,
                                        self.overlays.bar_width(self.hwnd),
                                    ) {
                                        return false;
                                    }
                                    self.update_modes(input);
                                }
                            }
                        }
                        continue;
                    }
                    if input.is_none() && message.wParam.0 == 27 {
                        return false;
                    }
                }
                if let Some(input) = input.as_deref_mut() {
                    if !input.message(
                        self.hwnd,
                        &message,
                        self.video_size,
                        self.overlays.bar_width(self.hwnd),
                    ) {
                        return false;
                    }
                    self.update_modes(input);
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            self.overlays.update(
                self.hwnd,
                self.vsync,
                self.immersion,
                self.relative,
                self.gamepad,
                self.fullscreen.is_some(),
            );
            true
        }
    }
    fn toggle_fullscreen(&mut self) {
        unsafe {
            if let Some(rect) = self.fullscreen.take() {
                SetWindowLongW(
                    self.hwnd,
                    GWL_STYLE,
                    WS_OVERLAPPEDWINDOW.0 as i32 | WS_VISIBLE.0 as i32,
                );
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_FRAMECHANGED | SWP_NOZORDER,
                );
            } else {
                let mut rect = RECT::default();
                if GetWindowRect(self.hwnd, &mut rect).is_err() {
                    return;
                }
                let mut monitor = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if !GetMonitorInfoW(
                    MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST),
                    &mut monitor,
                )
                .as_bool()
                {
                    return;
                }
                self.fullscreen = Some(rect);
                SetWindowLongW(self.hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as i32);
                let r = monitor.rcMonitor;
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_FRAMECHANGED | SWP_NOZORDER,
                );
            }
        }
        self.notify(if self.fullscreen.is_some() {
            "Pantalla completa"
        } else {
            "Modo ventana"
        });
    }
    pub fn notify(&mut self, text: &str) {
        self.overlays.toast(text, Duration::from_millis(2200));
    }
    pub fn set_android_host(&mut self, android_host: bool) {
        self.android_host = android_host;
        self.overlays.android_visible = android_host;
    }
    pub fn connected(&mut self, transport: &str, e2e: bool) {
        self.overlays.set_transport(transport);
        let mode = if e2e {
            format!("{transport} E2E")
        } else {
            transport.to_string()
        };
        self.overlays.toast(
            &format!("Conectado [{mode}] · Pulsa Shift+F1 para ver los atajos"),
            Duration::from_secs(3),
        );
    }
    pub fn set_gamepad(&mut self, connected: bool) {
        if self.gamepad != connected {
            self.gamepad = connected;
            self.notify(if connected {
                "Mando conectado (Xbox 360 virtual)"
            } else {
                "Mando desconectado"
            });
        }
    }
    pub fn set_host_cursor(&self, kind: u8) {
        let changed = HOST_CURSOR.with(|cursor| cursor.replace(kind) != kind);
        if changed && !RELATIVE_CURSOR.with(|mode| mode.get()) {
            unsafe {
                let mut point = POINT::default();
                if GetCursorPos(&mut point).is_ok() && WindowFromPoint(point) == self.hwnd {
                    let _ = ScreenToClient(self.hwnd, &mut point);
                    let mut bounds = RECT::default();
                    if GetClientRect(self.hwnd, &mut bounds).is_ok()
                        && point.x >= 0
                        && point.y >= 0
                        && point.x < bounds.right
                        && point.y < bounds.bottom
                    {
                        apply_cursor();
                    }
                }
            }
        }
    }
    fn update_modes(&mut self, input: &crate::input::InputCapture) {
        let relative = input.relative();
        let immersion = input.immersion();
        RELATIVE_CURSOR.with(|mode| mode.set(relative));
        if self.relative != relative {
            self.relative = relative;
            self.notify(if relative {
                "Mouse de Juego (Relativo): ACTIVADO"
            } else {
                "Mouse de Escritorio (Absoluto)"
            });
        }
        if self.immersion != immersion {
            self.immersion = immersion;
            self.notify(if immersion {
                "Modo Inmersion: ACTIVADO (Alt+Tab / Win -> Host)"
            } else {
                "Modo Inmersion: DESACTIVADO"
            });
        }
    }
    pub fn set_hud(&mut self, text: &str) {
        self.overlays.metrics(text);
    }

    pub fn set_title(&self, title: &str) {
        let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let _ = SetWindowTextW(self.hwnd, PCWSTR(wide.as_ptr()));
        }
    }
    fn texture(
        &self,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
    ) -> Result<(ID3D11Texture2D, Option<ID3D11ShaderResourceView>)> {
        unsafe {
            let mut texture = None;
            self.device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: format,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut texture),
            )?;
            let texture = texture.unwrap();
            let mut view = None;
            self.device
                .CreateShaderResourceView(&texture, None, Some(&mut view))?;
            Ok((texture, view))
        }
    }
    fn create_hw_nv12(&self, width: u32, height: u32) -> Result<HwNv12> {
        unsafe {
            let mut texture = None;
            self.device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_NV12,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut texture),
            )?;
            let texture = texture.unwrap();
            let mut views = [None, None];
            for (view, format) in views
                .iter_mut()
                .zip([DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM])
            {
                self.device.CreateShaderResourceView(
                    &texture,
                    Some(&D3D11_SHADER_RESOURCE_VIEW_DESC {
                        Format: format,
                        ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
                        Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                            Texture2D: D3D11_TEX2D_SRV {
                                MostDetailedMip: 0,
                                MipLevels: 1,
                            },
                        },
                    }),
                    Some(view),
                )?;
            }
            Ok(HwNv12 { texture, views })
        }
    }

    fn render_hw(
        &mut self,
        surface: &crate::decoder::HwSurface,
        width: u32,
        height: u32,
    ) -> Result<()> {
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            surface.texture.GetDesc(&mut desc);
            let size = (desc.Width, desc.Height);
            if self.hw_size != Some(size) {
                self.hw_nv12 = self.create_hw_nv12(size.0, size.1).ok();
                self.hw_size = Some(size);
            }
            if !self.hw_path_logged {
                let path = if self.hw_nv12.is_some() {
                    "D3D11_NV12_SHADER"
                } else {
                    "D3D11_VIDEO_PROCESSOR"
                };
                println!("[client-render] hw_path={path}");
                self.hw_path_logged = true;
            }
            if let Some(nv12) = &self.hw_nv12 {
                self.context.PSSetShaderResources(0, Some(&[None, None]));
                self.context.CopySubresourceRegion(
                    &nv12.texture,
                    0,
                    0,
                    0,
                    0,
                    &surface.texture,
                    surface.subresource,
                    None,
                );
                let views = nv12.views.clone();
                return self.draw_shader(&views, (width, height), size);
            }
            self.render_hw_video_processor(surface, width, height)
        }
    }

    fn render_hw_video_processor(
        &mut self,
        surface: &crate::decoder::HwSurface,
        width: u32,
        height: u32,
    ) -> Result<()> {
        unsafe {
            let device: ID3D11VideoDevice = self.device.cast()?;
            let context: ID3D11VideoContext = self.context.cast()?;
            let (w, h) = self.size;
            let key = (width, height, w, h);
            if self.processor.as_ref().map(|p| p.2) != Some(key) {
                let description = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                    InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                    InputFrameRate: DXGI_RATIONAL {
                        Numerator: 60,
                        Denominator: 1,
                    },
                    InputWidth: width,
                    InputHeight: height,
                    OutputFrameRate: DXGI_RATIONAL {
                        Numerator: 60,
                        Denominator: 1,
                    },
                    OutputWidth: w,
                    OutputHeight: h,
                    Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
                };
                let enumerator = device.CreateVideoProcessorEnumerator(&description)?;
                let processor = device.CreateVideoProcessor(&enumerator, 0)?;
                context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
                if let Ok(context1) = context.cast::<ID3D11VideoContext1>() {
                    context1.VideoProcessorSetStreamColorSpace1(
                        &processor,
                        0,
                        DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
                    );
                    context1.VideoProcessorSetOutputColorSpace1(
                        &processor,
                        DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
                    );
                } else {
                    context.VideoProcessorSetStreamColorSpace(
                        &processor,
                        0,
                        &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0x14 },
                    );
                    context.VideoProcessorSetOutputColorSpace(
                        &processor,
                        &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 },
                    );
                }
                self.processor = Some((enumerator, processor, key));
            }
            let (enumerator, processor, _) = self.processor.as_ref().unwrap();
            let mut input = None;
            device.CreateVideoProcessorInputView(
                &surface.texture,
                enumerator,
                &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    FourCC: 0,
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPIV {
                            MipSlice: 0,
                            ArraySlice: surface.subresource,
                        },
                    },
                },
                Some(&mut input),
            )?;
            self.context.OMSetRenderTargets(None, None);
            let back: ID3D11Texture2D = self.swap.GetBuffer(0)?;
            let mut output = None;
            device.CreateVideoProcessorOutputView(
                &back,
                enumerator,
                &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                    },
                },
                Some(&mut output),
            )?;
            let fit =
                crate::overlay::fit_video(w, h, width, height, self.overlays.bar_width(self.hwnd));
            let source = RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            };
            let dest = RECT {
                left: fit.left as i32,
                top: fit.top as i32,
                right: (fit.left + fit.width) as i32,
                bottom: (fit.top + fit.height) as i32,
            };
            if dest.left != 0 || dest.top != 0 || dest.right != w as i32 || dest.bottom != h as i32
            {
                if self.target.is_none() {
                    self.device
                        .CreateRenderTargetView(&back, None, Some(&mut self.target))?;
                }
                self.context
                    .ClearRenderTargetView(self.target.as_ref().unwrap(), &[0.0, 0.0, 0.0, 1.0]);
            }
            context.VideoProcessorSetStreamSourceRect(processor, 0, true, Some(&source));
            context.VideoProcessorSetStreamDestRect(processor, 0, true, Some(&dest));
            context.VideoProcessorSetOutputTargetRect(processor, true, Some(&dest));
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(input),
                ..Default::default()
            };
            let result = context.VideoProcessorBlt(
                processor,
                output.as_ref().unwrap(),
                0,
                std::slice::from_ref(&stream),
            );
            drop(std::mem::ManuallyDrop::take(&mut stream.pInputSurface));
            result?;
            self.present()?;
            Ok(())
        }
    }
    fn present(&self) -> Result<()> {
        unsafe {
            if self.vsync {
                self.swap.Present(1, DXGI_PRESENT(0)).ok()
            } else {
                self.swap.Present(0, self.present_flags).ok()
            }
        }
    }

    pub fn render(&mut self, frame: &DecodedFrame) -> Result<()> {
        self.video_size = (frame.width, frame.height);
        unsafe {
            let mut rect = RECT::default();
            GetClientRect(self.hwnd, &mut rect)?;
            let size = (
                (rect.right - rect.left) as u32,
                (rect.bottom - rect.top) as u32,
            );
            if size.0 == 0 || size.1 == 0 {
                return Ok(());
            }
            if self.size != size {
                self.context.OMSetRenderTargets(None, None);
                self.target.take();
                self.swap
                    .ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, self.swap_flags)?;
                self.size = size;
            }
            if let Some(surface) = &frame.hardware {
                return self.render_hw(surface, frame.width, frame.height);
            }
            if self.planes.as_ref().map(|p| p.size) != Some((frame.width, frame.height)) {
                let (y, yv) = self.texture(frame.width, frame.height, DXGI_FORMAT_R8_UNORM)?;
                let (uv, uvv) =
                    self.texture(frame.width / 2, frame.height / 2, DXGI_FORMAT_R8G8_UNORM)?;
                self.planes = Some(Planes {
                    y,
                    uv,
                    views: [yv, uvv],
                    size: (frame.width, frame.height),
                });
            }
            let offset = (frame.stride * frame.surface_height) as usize;
            if frame.nv12.len() < offset + frame.stride as usize * (frame.height / 2) as usize {
                return Err(Error::from_hresult(E_INVALIDARG));
            }
            let planes = self.planes.as_ref().unwrap();
            self.context.PSSetShaderResources(0, Some(&[None, None]));
            self.context.UpdateSubresource(
                &planes.y,
                0,
                None,
                frame.nv12.as_ptr().cast(),
                frame.stride,
                0,
            );
            self.context.UpdateSubresource(
                &planes.uv,
                0,
                None,
                frame.nv12[offset..].as_ptr().cast(),
                frame.stride,
                0,
            );
            let views = planes.views.clone();
            self.draw_shader(
                &views,
                (frame.width, frame.height),
                (frame.width, frame.height),
            )
        }
    }

    fn draw_shader(
        &mut self,
        views: &[Option<ID3D11ShaderResourceView>; 2],
        visible: (u32, u32),
        texture: (u32, u32),
    ) -> Result<()> {
        unsafe {
            let size = self.size;
            let crop = [
                visible.0 as f32 / texture.0 as f32,
                visible.1 as f32 / texture.1 as f32,
                1.0 / texture.0 as f32,
                1.0 / texture.1 as f32,
            ];
            self.context
                .UpdateSubresource(&self.crop_buffer, 0, None, crop.as_ptr().cast(), 0, 0);
            self.context
                .PSSetConstantBuffers(0, Some(&[Some(self.crop_buffer.clone())]));
            if self.target.is_none() {
                let back: ID3D11Texture2D = self.swap.GetBuffer(0)?;
                self.device
                    .CreateRenderTargetView(&back, None, Some(&mut self.target))?;
            }
            self.context
                .OMSetRenderTargets(Some(&[self.target.clone()]), None);
            let fit = crate::overlay::fit_video(
                size.0,
                size.1,
                visible.0,
                visible.1,
                self.overlays.bar_width(self.hwnd),
            );
            let (vw, vh) = (fit.width as f32, fit.height as f32);
            if fit.width < size.0 || fit.height < size.1 {
                self.context
                    .ClearRenderTargetView(self.target.as_ref().unwrap(), &[0.0, 0.0, 0.0, 1.0]);
            }
            self.context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: fit.left as f32,
                TopLeftY: fit.top as f32,
                Width: vw,
                Height: vh,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            self.context
                .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.context.VSSetShader(&self.vs, None);
            self.context.PSSetShader(&self.ps, None);
            self.context
                .PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            self.context.PSSetShaderResources(0, Some(views));
            self.context.Draw(3, 0);
            self.present()?;
            Ok(())
        }
    }
}
impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
