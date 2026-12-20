use crate::video::FRAME_ID;
use std::{
    collections::VecDeque,
    mem::ManuallyDrop,
    net::UdpSocket,
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};
use vikingo_proto::video::split_frame_to_chunks;
use windows::{
    core::{s, Error, Interface, Result, GUID},
    Win32::{
        Foundation::*,
        Graphics::{
            Direct3D::{Fxc::*, *},
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        Media::MediaFoundation::*,
        System::{
            Com::*,
            Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST},
            Variant::*,
        },
    },
};

pub struct NativeStream {
    pub codec: u8,
    stop: Arc<AtomicBool>,
    key: Arc<AtomicBool>,
    bitrate: Arc<std::sync::atomic::AtomicU8>,
    worker: Option<thread::JoinHandle<()>>,
    monitor: mpsc::Sender<(usize, mpsc::SyncSender<Result<()>>)>,
}
impl NativeStream {
    pub fn start(
        socket: Arc<UdpSocket>,
        addr: crate::engine::Destinations,
        fps: u8,
        bitrate: u8,
        width: u32,
        height: u32,
        codec: u8,
    ) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let key = Arc::new(AtomicBool::new(false));
        let stop_worker = stop.clone();
        let key_worker = key.clone();
        let requested_bitrate = Arc::new(std::sync::atomic::AtomicU8::new(bitrate));
        let bitrate_worker = requested_bitrate.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let (monitor, monitor_requests) = mpsc::channel();
        let worker = thread::spawn(move || unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let init = CoInitializeEx(None, COINIT_MULTITHREADED);
            if let Err(error) = init.ok() {
                let _ = tx.send(Err(error));
                return;
            }
            if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                let _ = tx.send(Err(error));
                CoUninitialize();
                return;
            }
            let pipeline =
                Pipeline::new(fps, bitrate, width, height, codec, None).or_else(|error| {
                    if codec == 1 {
                        eprintln!("[host-video] HEVC unavailable, fallback H.264: {error}");
                        Pipeline::new(fps, bitrate, width, height, 0, None)
                    } else {
                        Err(error)
                    }
                });
            match pipeline {
                Ok(mut pipeline) => {
                    let _ = tx.send(Ok(pipeline.codec));
                    if let Err(error) = pipeline.run(
                        socket,
                        addr,
                        stop_worker,
                        key_worker,
                        bitrate_worker,
                        monitor_requests,
                    ) {
                        eprintln!(
                            "[host-video] native runtime failure HRESULT=0x{:08X}: {error}",
                            error.code().0 as u32
                        );
                    }
                }
                Err(error) => {
                    let _ = tx.send(Err(error));
                }
            }
            let _ = MFShutdown();
            CoUninitialize();
        });
        match rx.recv() {
            Ok(Ok(codec)) => Ok(Self {
                codec,
                stop,
                key,
                bitrate: requested_bitrate,
                worker: Some(worker),
                monitor,
            }),
            Ok(Err(e)) => {
                let _ = worker.join();
                Err(e)
            }
            Err(_) => {
                let _ = worker.join();
                Err(Error::from_hresult(E_FAIL))
            }
        }
    }
    pub fn switch_monitor(&self, index: usize) -> Result<()> {
        let (reply, result) = mpsc::sync_channel(1);
        self.monitor
            .send((index, reply))
            .map_err(|_| Error::from_hresult(E_FAIL))?;
        result.recv().map_err(|_| Error::from_hresult(E_FAIL))?
    }
    pub fn set_bitrate(&self, value: u8) {
        self.bitrate.store(value, Ordering::Release);
    }
    pub fn request_keyframe(&self) {
        self.key.store(true, Ordering::Release);
    }
}
impl Drop for NativeStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
const COLOR_SHADER: &str = r#"
struct V { float4 position: SV_Position; float2 uv: TEXCOORD0; };
V vs(uint i: SV_VertexID) {
    V o; o.uv=float2((i<<1)&2,i&2);
    o.position=float4(o.uv*float2(2,-2)+float2(-1,1),0,1);
    return o;
}
Texture2D<float4> texBGRA:register(t0);
SamplerState samp:register(s0);
float ps_y(V v):SV_Target {
    float3 rgb=texBGRA.Sample(samp,v.uv).rgb;
    return saturate(dot(rgb,float3(0.2126,0.7152,0.0722))*(219.0/255.0)+16.0/255.0);
}
float2 ps_uv(V v):SV_Target {
    float3 rgb=texBGRA.Sample(samp,v.uv).rgb;
    float cb=dot(rgb,float3(-0.114572,-0.385428,0.5))*(224.0/255.0)+128.0/255.0;
    float cr=dot(rgb,float3(0.5,-0.454153,-0.045847))*(224.0/255.0)+128.0/255.0;
    return saturate(float2(cb,cr));
}
"#;

struct ShaderConverter {
    vs: ID3D11VertexShader,
    y: ID3D11PixelShader,
    uv: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    source_copy: Option<(ID3D11Texture2D, ID3D11ShaderResourceView)>,
}

impl ShaderConverter {
    fn new(device: &ID3D11Device) -> Result<Self> {
        unsafe {
            let compile = |entry, target| -> Result<windows::Win32::Graphics::Direct3D::ID3DBlob> {
                let mut blob = None;
                D3DCompile(
                    COLOR_SHADER.as_ptr().cast(),
                    COLOR_SHADER.len(),
                    None,
                    None,
                    None,
                    entry,
                    target,
                    0,
                    0,
                    &mut blob,
                    None,
                )?;
                Ok(blob.unwrap())
            };
            let vs_blob = compile(s!("vs"), s!("vs_4_0"))?;
            let mut vs = None;
            device.CreateVertexShader(
                std::slice::from_raw_parts(
                    vs_blob.GetBufferPointer().cast(),
                    vs_blob.GetBufferSize(),
                ),
                None,
                Some(&mut vs),
            )?;
            let pixel = |entry| -> Result<ID3D11PixelShader> {
                let blob = compile(entry, s!("ps_4_0"))?;
                let mut shader = None;
                device.CreatePixelShader(
                    std::slice::from_raw_parts(
                        blob.GetBufferPointer().cast(),
                        blob.GetBufferSize(),
                    ),
                    None,
                    Some(&mut shader),
                )?;
                Ok(shader.unwrap())
            };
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
            Ok(Self {
                vs: vs.unwrap(),
                y: pixel(s!("ps_y"))?,
                uv: pixel(s!("ps_uv"))?,
                sampler: sampler.unwrap(),
                source_copy: None,
            })
        }
    }

    fn views(
        device: &ID3D11Device,
        texture: &ID3D11Texture2D,
    ) -> Result<[Option<ID3D11RenderTargetView>; 2]> {
        unsafe {
            let mut views = [None, None];
            for (view, format) in views
                .iter_mut()
                .zip([DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM])
            {
                device.CreateRenderTargetView(
                    texture,
                    Some(&D3D11_RENDER_TARGET_VIEW_DESC {
                        Format: format,
                        ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
                        Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 {
                            Texture2D: D3D11_TEX2D_RTV { MipSlice: 0 },
                        },
                    }),
                    Some(view),
                )?;
            }
            Ok(views)
        }
    }

    fn convert(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        desktop: &ID3D11Texture2D,
        views: &[Option<ID3D11RenderTargetView>; 2],
        width: u32,
        height: u32,
    ) -> Result<()> {
        unsafe {
            let mut view = None;
            let source = if self.source_copy.is_none()
                && device
                    .CreateShaderResourceView(desktop, None, Some(&mut view))
                    .is_ok()
            {
                view.unwrap()
            } else {
                if self.source_copy.is_none() {
                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                    desktop.GetDesc(&mut desc);
                    desc.Usage = D3D11_USAGE_DEFAULT;
                    desc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
                    desc.CPUAccessFlags = 0;
                    desc.MiscFlags = 0;
                    let mut texture = None;
                    device.CreateTexture2D(&desc, None, Some(&mut texture))?;
                    let texture = texture.unwrap();
                    let mut view = None;
                    device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
                    self.source_copy = Some((texture, view.unwrap()));
                }
                let (texture, view) = self.source_copy.as_ref().unwrap();
                context.CopyResource(texture, desktop);
                view.clone()
            };
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.vs, None);
            context.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            context.PSSetShaderResources(0, Some(&[Some(source)]));
            for (index, shader) in [&self.y, &self.uv].into_iter().enumerate() {
                let scale = (index + 1) as u32;
                context.OMSetRenderTargets(Some(&views[index..index + 1]), None);
                context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    Width: (width / scale) as f32,
                    Height: (height / scale) as f32,
                    MaxDepth: 1.0,
                    ..Default::default()
                }]));
                context.PSSetShader(shader, None);
                context.Draw(3, 0);
            }
            context.OMSetRenderTargets(None, None);
            context.PSSetShaderResources(0, Some(&[None]));
            context.Flush();
            Ok(())
        }
    }
}

struct VideoProcessorFallback {
    device: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
}

impl VideoProcessorFallback {
    fn new(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        width: u32,
        height: u32,
        output_width: u32,
        output_height: u32,
        fps: u8,
    ) -> Result<Self> {
        unsafe {
            let video_device: ID3D11VideoDevice = device.cast()?;
            let video_context: ID3D11VideoContext = context.cast()?;
            let rate = DXGI_RATIONAL {
                Numerator: fps as u32,
                Denominator: 1,
            };
            let description = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: width,
                InputHeight: height,
                OutputFrameRate: rate,
                OutputWidth: output_width,
                OutputHeight: output_height,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
            };
            let enumerator = video_device.CreateVideoProcessorEnumerator(&description)?;
            let processor = video_device.CreateVideoProcessor(&enumerator, 0)?;
            video_context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            if let Ok(vc) = video_context.cast::<ID3D11VideoContext1>() {
                vc.VideoProcessorSetStreamColorSpace1(
                    &processor,
                    0,
                    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
                );
                vc.VideoProcessorSetOutputColorSpace1(
                    &processor,
                    DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
                );
            } else {
                video_context.VideoProcessorSetStreamColorSpace(
                    &processor,
                    0,
                    &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 },
                );
                video_context.VideoProcessorSetOutputColorSpace(
                    &processor,
                    &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0x14 },
                );
            }
            Ok(Self {
                device: video_device,
                context: video_context,
                enumerator,
                processor,
            })
        }
    }

    fn view(&self, texture: &ID3D11Texture2D) -> Result<ID3D11VideoProcessorOutputView> {
        unsafe {
            let mut view = None;
            self.device.CreateVideoProcessorOutputView(
                texture,
                &self.enumerator,
                &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                    },
                },
                Some(&mut view),
            )?;
            Ok(view.unwrap())
        }
    }

    fn convert(
        &self,
        desktop: &ID3D11Texture2D,
        output: &ID3D11VideoProcessorOutputView,
    ) -> Result<()> {
        unsafe {
            let mut input = None;
            self.device.CreateVideoProcessorInputView(
                desktop,
                &self.enumerator,
                &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    FourCC: 0,
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VPIV {
                            MipSlice: 0,
                            ArraySlice: 0,
                        },
                    },
                },
                Some(&mut input),
            )?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(input),
                ..Default::default()
            };
            let result = self.context.VideoProcessorBlt(
                &self.processor,
                output,
                0,
                std::slice::from_ref(&stream),
            );
            drop(ManuallyDrop::take(&mut stream.pInputSurface));
            result
        }
    }
}
enum ColorConverter {
    Shader(ShaderConverter),
    Processor(VideoProcessorFallback),
}
enum ColorViews {
    Shader([Option<ID3D11RenderTargetView>; 2]),
    Processor(ID3D11VideoProcessorOutputView),
}
fn nv12_texture(
    device: &ID3D11Device,
    width: u32,
    height: u32,
    staging: bool,
) -> Result<ID3D11Texture2D> {
    unsafe {
        let mut texture = None;
        device.CreateTexture2D(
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
                Usage: if staging {
                    D3D11_USAGE_STAGING
                } else {
                    D3D11_USAGE_DEFAULT
                },
                BindFlags: if staging {
                    0
                } else {
                    D3D11_BIND_RENDER_TARGET.0 as u32
                },
                CPUAccessFlags: if staging {
                    D3D11_CPU_ACCESS_READ.0 as u32
                } else {
                    0
                },
                ..Default::default()
            },
            None,
            Some(&mut texture),
        )?;
        Ok(texture.unwrap())
    }
}
struct Pipeline {
    codec: u8,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    output: IDXGIOutput1,
    duplication: IDXGIOutputDuplication,
    converter: ColorConverter,
    transform: IMFTransform,
    _manager: Option<IMFDXGIDeviceManager>,
    events: Option<IMFMediaEventGenerator>,
    fps: u8,
    encoder_mode: &'static str,
    width: u32,
    height: u32,
    last: Option<usize>,
    pool: Vec<(ID3D11Texture2D, ColorViews)>,
    next_slot: usize,
    header: Vec<u8>,
    time: i64,
}
impl Pipeline {
    fn new(
        fps: u8,
        bitrate: u8,
        width: u32,
        height: u32,
        codec: u8,
        monitor: Option<usize>,
    ) -> Result<Self> {
        unsafe {
            let outputs = active_outputs()?;
            let index = match monitor {
                Some(index) => index,
                None => selected_index(&outputs)?,
            };
            let (adapter, output, _) = outputs.into_iter().nth(index).ok_or_else(|| {
                Error::new(DXGI_ERROR_NOT_FOUND, "selected monitor is not active")
            })?;
            let mut device = None;
            let mut context = None;
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = device.unwrap();
            let _ = device
                .cast::<IDXGIDevice>()
                .and_then(|d| d.SetGPUThreadPriority(7));
            let context = context.unwrap();
            let multithread: ID3D11Multithread = context.cast()?;
            let _ = multithread.SetMultithreadProtected(true);
            let duplication = output.DuplicateOutput(&device)?;
            let desc = duplication.GetDesc();
            let source_width = desc.ModeDesc.Width;
            let source_height = desc.ModeDesc.Height;
            if width % 2 != 0 || height % 2 != 0 {
                return Err(Error::new(E_INVALIDARG, "NV12 requires even dimensions"));
            }
            let input = MFT_REGISTER_TYPE_INFO {
                guidMajorType: MFMediaType_Video,
                guidSubtype: MFVideoFormat_NV12,
            };
            let out = MFT_REGISTER_TYPE_INFO {
                guidMajorType: MFMediaType_Video,
                guidSubtype: if codec == 1 {
                    MFVideoFormat_HEVC
                } else {
                    MFVideoFormat_H264
                },
            };
            let mut found = None;
            let mut last_error = Error::new(MF_E_TOPO_CODEC_NOT_FOUND, "no H.264 encoder MFT");
            let mut hardware = true;
            for flags in [
                MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
                MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER,
            ] {
                if codec == 1 && !hardware {
                    break;
                }
                let mut activates: *mut Option<IMFActivate> = ptr::null_mut();
                let mut count = 0;
                if let Err(e) = MFTEnumEx(
                    MFT_CATEGORY_VIDEO_ENCODER,
                    flags,
                    Some(&input),
                    Some(&out),
                    &mut activates,
                    &mut count,
                ) {
                    last_error = e;
                    hardware = false;
                    continue;
                }
                let mut candidates = Vec::new();
                for i in 0..count as usize {
                    if let Some(value) = ptr::read(activates.add(i)) {
                        candidates.push(value);
                    }
                }
                CoTaskMemFree(Some(activates.cast()));
                for activation in candidates {
                    match Self::configure(&activation, &device, width, height, fps, bitrate, codec)
                    {
                        Ok(value) => {
                            found = Some(value);
                            break;
                        }
                        Err(e) => {
                            last_error = e;
                            let _ = activation.ShutdownObject();
                        }
                    }
                }
                if found.is_some() {
                    break;
                }
                hardware = false;
            }
            let (transform, manager, events, header) = found.ok_or(last_error)?;
            let encoder_mode = if hardware {
                "NATIVE_DXGI_MF"
            } else {
                "NATIVE_DXGI_MF_SOFTWARE"
            };
            println!(
                "[host-video] encoder_mode={} gpu_input={} res={}x{}",
                encoder_mode,
                manager.is_some(),
                width,
                height
            );
            let textures = (0..6)
                .map(|_| nv12_texture(&device, width, height, false))
                .collect::<Result<Vec<_>>>()?;
            let shader_views = textures
                .iter()
                .map(|texture| ShaderConverter::views(&device, texture))
                .collect::<Result<Vec<_>>>();
            let (converter, pool) = match shader_views {
                Ok(views) => {
                    let shader = ShaderConverter::new(&device)?;
                    println!("[host-video] color_path=D3D11_BGRA_TO_NV12_SHADER");
                    (
                        ColorConverter::Shader(shader),
                        textures
                            .into_iter()
                            .zip(views.into_iter().map(ColorViews::Shader))
                            .collect(),
                    )
                }
                Err(error) => {
                    eprintln!("[host-video] NV12 plane RTV unavailable: {error}");
                    let processor = VideoProcessorFallback::new(
                        &device,
                        &context,
                        source_width,
                        source_height,
                        width,
                        height,
                        fps,
                    )?;
                    let pool = textures
                        .into_iter()
                        .map(|texture| {
                            let view = processor.view(&texture)?;
                            Ok((texture, ColorViews::Processor(view)))
                        })
                        .collect::<Result<Vec<_>>>()?;
                    println!("[host-video] color_path=D3D11_VIDEO_PROCESSOR");
                    (ColorConverter::Processor(processor), pool)
                }
            };
            let pipeline = Self {
                codec,
                device,
                context,
                output,
                duplication,
                converter,
                transform,
                _manager: manager,
                events,
                fps,
                encoder_mode,
                width,
                height,
                last: None,
                pool,
                next_slot: 0,
                header,
                time: 0,
            };
            Ok(pipeline)
        }
    }
    fn configure(
        activation: &IMFActivate,
        device: &ID3D11Device,
        width: u32,
        height: u32,
        fps: u8,
        bitrate: u8,
        codec: u8,
    ) -> Result<(
        IMFTransform,
        Option<IMFDXGIDeviceManager>,
        Option<IMFMediaEventGenerator>,
        Vec<u8>,
    )> {
        unsafe {
            let transform: IMFTransform = activation.ActivateObject()?;
            let attrs = transform.GetAttributes()?;
            let events = if attrs.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0 {
                attrs.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
                Some(transform.cast()?)
            } else {
                None
            };
            let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
            let mut manager = None;
            let mut token = 0;
            if MFCreateDXGIDeviceManager(&mut token, &mut manager).is_ok() {
                if let Some(m) = manager.as_ref() {
                    if m.ResetDevice(device, token)
                        .and_then(|_| {
                            transform
                                .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, m.as_raw() as usize)
                        })
                        .is_err()
                    {
                        manager = None;
                    }
                }
            }
            if let Ok(api) = transform.cast::<ICodecAPI>() {
                set_bool(&api, &CODECAPI_AVLowLatencyMode, true);
                if !set_u32(
                    &api,
                    &CODECAPI_AVEncCommonRateControlMode,
                    eAVEncCommonRateControlMode_CBR.0 as u32,
                ) {
                    return Err(Error::new(E_FAIL, "encoder rejected CBR rate control"));
                }
                println!("[host-video] rate_control=CBR");
                set_u32(
                    &api,
                    &CODECAPI_AVEncCommonMeanBitRate,
                    bitrate as u32 * 1_000_000,
                );
                set_u32(&api, &CODECAPI_AVEncMPVGOPSize, 300);
                set_u32(
                    &api,
                    &CODECAPI_AVEncCommonMaxBitRate,
                    bitrate as u32 * 1_000_000,
                );
                set_u32(&api, &CODECAPI_AVEncCommonQualityVsSpeed, 50);
                set_u32(&api, &CODECAPI_AVEncMPVDefaultBPictureCount, 0);
            }
            let make_type = |subtype: &GUID| -> Result<IMFMediaType> {
                let ty = MFCreateMediaType()?;
                ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                ty.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                ty.SetUINT64(&MF_MT_FRAME_SIZE, ((width as u64) << 32) | height as u64)?;
                ty.SetUINT64(&MF_MT_FRAME_RATE, ((fps as u64) << 32) | 1)?;
                ty.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
                ty.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                ty.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
                ty.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
                ty.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
                ty.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
                Ok(ty)
            };
            let output = make_type(if codec == 1 {
                &MFVideoFormat_HEVC
            } else {
                &MFVideoFormat_H264
            })?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, bitrate as u32 * 1_000_000)?;
            output.SetUINT32(&MF_MT_MPEG2_PROFILE, if codec == 1 { 1 } else { 100 })?;
            transform.SetOutputType(0, &output, 0)?;
            let input = make_type(&MFVideoFormat_NV12)?;
            transform.SetInputType(0, &input, 0)?;
            let mut header = Vec::new();
            if let Ok(ty) = transform.GetOutputCurrentType(0) {
                if let Ok(size) = ty.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) {
                    header.resize(size as usize, 0);
                    let _ = ty.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut header, None);
                }
            }
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok((transform, manager, events, header))
        }
    }
    fn capture(&mut self, slot: usize) -> Result<Option<usize>> {
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource = None;
            match self.duplication.AcquireNextFrame(
                if self.last.is_some() { 0 } else { 16 },
                &mut info,
                &mut resource,
            ) {
                Ok(()) => {
                    if info.LastPresentTime == 0 && self.last.is_some() {
                        self.duplication.ReleaseFrame()?;
                        return Ok(self.last);
                    }
                    let result = (|| -> Result<usize> {
                        let desktop: ID3D11Texture2D = resource.unwrap().cast()?;
                        match (&mut self.converter, &self.pool[slot].1) {
                            (ColorConverter::Shader(shader), ColorViews::Shader(views)) => shader
                                .convert(
                                &self.device,
                                &self.context,
                                &desktop,
                                views,
                                self.width,
                                self.height,
                            )?,
                            (ColorConverter::Processor(processor), ColorViews::Processor(view)) => {
                                processor.convert(&desktop, view)?;
                                self.context.Flush();
                            }
                            _ => unreachable!("conversion path and texture pool must match"),
                        }
                        Ok(slot)
                    })();
                    let release = self.duplication.ReleaseFrame();
                    let texture = result?;
                    release?;
                    self.last = Some(texture);
                    Ok(Some(texture))
                }
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => Ok(self.last),
                Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                    self.duplication = self.output.DuplicateOutput(&self.device)?;
                    self.last = None;
                    Ok(None)
                }
                Err(e) => Err(e),
            }
        }
    }
    fn submit(&mut self, texture: &ID3D11Texture2D) -> Result<()> {
        unsafe {
            let sample = MFCreateSample()?;
            let buffer = if self._manager.is_some() {
                MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, texture, 0, false)?
            } else {
                let staging = nv12_texture(&self.device, self.width, self.height, true)?;
                self.context.CopyResource(&staging, texture);
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                self.context
                    .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                let size = self.width * self.height * 3 / 2;
                let buffer = MFCreateMemoryBuffer(size)?;
                let mut data = ptr::null_mut();
                buffer.Lock(&mut data, None, None)?;
                for y in 0..self.height * 3 / 2 {
                    ptr::copy_nonoverlapping(
                        (mapped.pData as *const u8).add((y * mapped.RowPitch) as usize),
                        data.add((y * self.width) as usize),
                        self.width as usize,
                    );
                }
                buffer.Unlock()?;
                self.context.Unmap(&staging, 0);
                buffer.SetCurrentLength(size)?;
                buffer
            };
            if self._manager.is_some() {
                let _ = buffer.SetCurrentLength(self.width * self.height * 3 / 2);
            }
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(self.time)?;
            let duration = 10_000_000 / self.fps as i64;
            sample.SetSampleDuration(duration)?;
            self.transform.ProcessInput(0, &sample, 0)?;
            self.time += duration;
            Ok(())
        }
    }
    fn receive(&mut self) -> Result<Option<(Vec<u8>, bool)>> {
        unsafe {
            let info = self.transform.GetOutputStreamInfo(0)?;
            let sample = if info.dwFlags
                & ((MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0)
                    as u32)
                != 0
            {
                None
            } else {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(info.cbSize)?)?;
                Some(sample)
            };
            let mut out = MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(sample),
                pEvents: ManuallyDrop::new(None),
                dwStatus: 0,
            };
            let mut status = 0;
            let result =
                self.transform
                    .ProcessOutput(0, std::slice::from_mut(&mut out), &mut status);
            let sample = ManuallyDrop::take(&mut out.pSample);
            drop(ManuallyDrop::take(&mut out.pEvents));
            match result {
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let ty = self.transform.GetOutputAvailableType(0, 0)?;
                    self.transform.SetOutputType(0, &ty, 0)?;
                    if let Ok(len) = ty.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) {
                        self.header.resize(len as usize, 0);
                        let _ = ty.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut self.header, None);
                    }
                    return Ok(None);
                }
                result => result?,
            }
            let Some(sample) = sample else {
                return Ok(None);
            };
            let key = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
            let buffer = sample.ConvertToContiguousBuffer()?;
            let mut data = ptr::null_mut();
            let mut len = 0;
            buffer.Lock(&mut data, None, Some(&mut len))?;
            let bytes = std::slice::from_raw_parts(data, len as usize).to_vec();
            buffer.Unlock()?;
            let mut frame = annex_b(&bytes)?;
            let key = key || vikingo_proto::video::is_keyframe(&frame, self.codec);
            if key
                && !vikingo_proto::video::has_nal(
                    &frame,
                    self.codec,
                    if self.codec == 1 { 33 } else { 7 },
                )
                && !self.header.is_empty()
            {
                let mut headers = annex_b(&self.header)?;
                headers.extend(frame);
                frame = headers;
            }
            Ok(Some((frame, key)))
        }
    }
    fn run(
        &mut self,
        socket: Arc<UdpSocket>,
        addr: crate::engine::Destinations,
        stop: Arc<AtomicBool>,
        force: Arc<AtomicBool>,
        requested_bitrate: Arc<std::sync::atomic::AtomicU8>,
        monitor_requests: mpsc::Receiver<(usize, mpsc::SyncSender<Result<()>>)>,
    ) -> Result<()> {
        let start = Instant::now();
        let mut tick = start;
        let mut due = start;
        let interval = Duration::from_secs_f64(1.0 / self.fps as f64);
        let mut ready = self.events.is_none();
        let mut timestamps: VecDeque<(Instant, usize)> = VecDeque::new();
        let mut count = 0u64;
        let mut keys = 0u64;
        let mut bytes = 0u64;
        let mut active_bitrate = requested_bitrate.load(Ordering::Acquire);
        let mut latency = 0.0;
        let mut max_enc_ms = 0.0_f64;
        while !stop.load(Ordering::Acquire) {
            let desired = requested_bitrate.load(Ordering::Acquire);
            if let Ok((index, reply)) = monitor_requests.try_recv() {
                let result = Self::new(
                    self.fps,
                    desired,
                    self.width,
                    self.height,
                    self.codec,
                    Some(index),
                )
                .map(|pipeline| {
                    *self = pipeline;
                    timestamps.clear();
                    ready = self.events.is_none();
                    due = Instant::now();
                    active_bitrate = desired;
                    force.store(true, Ordering::Release);
                    ACTIVE_MONITOR.store(index, Ordering::Release);
                });
                let _ = reply.send(result);
            }
            if desired != active_bitrate {
                if let Ok(api) = self.transform.cast::<ICodecAPI>() {
                    let changed = set_u32(
                        &api,
                        &CODECAPI_AVEncCommonMeanBitRate,
                        desired as u32 * 1_000_000,
                    );
                    if changed {
                        let _ = set_u32(
                            &api,
                            &CODECAPI_AVEncCommonMaxBitRate,
                            desired as u32 * 1_000_000,
                        );
                        println!("[host-video] adaptive bitrate={desired} Mbps");
                    } else {
                        eprintln!("[host-video] encoder rejected dynamic bitrate={desired} Mbps");
                    }
                }
                active_bitrate = desired;
            }
            let mut outputs = 0;
            if let Some(events) = &self.events {
                unsafe {
                    loop {
                        match events.GetEvent(MF_EVENT_FLAG_NO_WAIT) {
                            Ok(event) => {
                                event.GetStatus()?.ok()?;
                                let ty = event.GetType()?;
                                if ty == METransformNeedInput.0 as u32 {
                                    ready = true;
                                } else if ty == METransformHaveOutput.0 as u32 {
                                    outputs += 1;
                                }
                            }
                            Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => break,
                            Err(e) => return Err(e),
                        }
                    }
                }
            } else {
                outputs = 1;
            }
            for _ in 0..outputs {
                if let Some((frame, key)) = self.receive()? {
                    let capture = timestamps
                        .pop_front()
                        .map(|(capture, _)| capture)
                        .unwrap_or_else(Instant::now);
                    let enc_ms = capture.elapsed().as_secs_f64() * 1000.0;
                    latency += enc_ms;
                    max_enc_ms = max_enc_ms.max(enc_ms);
                    let id = FRAME_ID.fetch_add(1, Ordering::Relaxed);
                    let chunks = split_frame_to_chunks(
                        id,
                        capture.saturating_duration_since(start).as_micros() as u64,
                        key,
                        &frame,
                    );
                    let pace = chunks.len() > 8;
                    for (index, packet) in chunks.iter().enumerate() {
                        let _ = crate::engine::fanout(&socket, packet, &addr);
                        if pace && index % 4 == 3 {
                            thread::yield_now();
                        }
                    }
                    count += 1;
                    keys += u64::from(key);
                    bytes += frame.len() as u64;
                }
            }
            if ready && Instant::now() >= due {
                let capture = Instant::now();
                let free = (0..self.pool.len())
                    .map(|i| (self.next_slot + i) % self.pool.len())
                    .find(|slot| {
                        Some(*slot) != self.last && !timestamps.iter().any(|(_, used)| used == slot)
                    });
                if let Some(slot) = free {
                    if let Some(captured) = self.capture(slot)? {
                        if force.swap(false, Ordering::AcqRel)
                            || self.time % (10_000_000 / self.fps as i64 * 300) == 0
                        {
                            if let Ok(api) = self.transform.cast::<ICodecAPI>() {
                                set_u32(&api, &CODECAPI_AVEncVideoForceKeyFrame, 1);
                            }
                        }
                        let texture = self.pool[captured].0.clone();
                        self.submit(&texture)?;
                        timestamps.push_back((capture, captured));
                        self.next_slot = (captured + 1) % self.pool.len();
                        ready = self.events.is_none();
                        due = (due + interval).max(Instant::now());
                    } else {
                        due = Instant::now() + interval;
                    }
                }
            }
            if tick.elapsed() >= Duration::from_secs(1) {
                let secs = tick.elapsed().as_secs_f64();
                println!("[host-video] encoder_mode={} fps={:.2} mbps={:.2} cap_enc_ms={:.2} max_ms={:.2} keyframes={}",self.encoder_mode,count as f64/secs,bytes as f64*8.0/secs/1e6,latency/count.max(1) as f64,max_enc_ms,keys);
                tick = Instant::now();
                count = 0;
                bytes = 0;
                keys = 0;
                latency = 0.0;
                max_enc_ms = 0.0;
            }
            if timestamps
                .front()
                .is_some_and(|(t, _)| t.elapsed() > Duration::from_secs(3))
            {
                return Err(Error::new(
                    E_FAIL,
                    "hardware encoder produced no output for 3 seconds",
                ));
            }
            if !timestamps.is_empty() {
                thread::yield_now();
            } else {
                thread::sleep(Duration::from_micros(500));
            }
        }
        Ok(())
    }
}
fn set_u32(api: &ICodecAPI, key: &GUID, value: u32) -> bool {
    unsafe {
        let value = VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                    vt: VT_UI4,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: VARIANT_0_0_0 { ulVal: value },
                }),
            },
        };
        api.SetValue(key, &value).is_ok()
    }
}
fn set_bool(api: &ICodecAPI, key: &GUID, value: bool) {
    unsafe {
        let value = VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                    vt: VT_BOOL,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: VARIANT_0_0_0 {
                        boolVal: if value { VARIANT_TRUE } else { VARIANT_FALSE },
                    },
                }),
            },
        };
        let _ = api.SetValue(key, &value);
    }
}
fn starts(data: &[u8]) -> bool {
    data.starts_with(&[0, 0, 1]) || data.starts_with(&[0, 0, 0, 1])
}
fn annex_b(data: &[u8]) -> Result<Vec<u8>> {
    if starts(data) {
        return Ok(data.to_vec());
    }
    let mut out = Vec::new();
    let mut pos = 0;
    while pos + 4 <= data.len() {
        let n = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        if n == 0 || n > data.len() - pos {
            return Err(Error::new(E_FAIL, "invalid H264 output framing"));
        }
        out.extend([0, 0, 0, 1]);
        out.extend(&data[pos..pos + n]);
        pos += n;
    }
    if pos != data.len() || out.is_empty() {
        return Err(Error::new(E_FAIL, "invalid H264 output framing"));
    }
    Ok(out)
}
#[cfg(test)]
fn has_nal(data: &[u8], ty: u8) -> bool {
    data.windows(4)
        .any(|w| w[..3] == [0, 0, 1] && w[3] & 31 == ty)
}
#[cfg(test)]
fn has_sps(data: &[u8]) -> bool {
    has_nal(data, 7)
}
#[cfg(test)]
fn is_key(data: &[u8]) -> bool {
    has_nal(data, 5) || has_sps(data)
}
#[cfg(test)]
#[test]
fn annex_b_conversion() {
    assert_eq!(
        annex_b(&[0, 0, 0, 2, 0x65, 0xaa]).unwrap(),
        vec![0, 0, 0, 1, 0x65, 0xaa]
    );
    assert!(is_key(&[0, 0, 1, 0x65]));
}

#[cfg(test)]
#[test]
fn bgra_to_nv12_shader_exact() -> Result<()> {
    unsafe {
        let mut device = None;
        let mut context = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let device = device.unwrap();
        let context = context.unwrap();
        let (width, height) = (64, 64);
        let mut pixels = Vec::new();
        for _ in 0..height {
            for x in 0..width {
                let value = if x < 20 {
                    0
                } else if x < 42 {
                    128
                } else {
                    255
                };
                pixels.extend_from_slice(&[value, value, value, 255u8]);
            }
        }
        let mut source = None;
        device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            },
            Some(&D3D11_SUBRESOURCE_DATA {
                pSysMem: pixels.as_ptr().cast(),
                SysMemPitch: width * 4,
                SysMemSlicePitch: 0,
            }),
            Some(&mut source),
        )?;
        let source = source.unwrap();
        let output = nv12_texture(&device, width, height, false)?;
        let views = ShaderConverter::views(&device, &output)?;
        let mut shader = ShaderConverter::new(&device)?;
        shader.convert(&device, &context, &source, &views, width, height)?;
        let staging = nv12_texture(&device, width, height, true)?;
        context.CopyResource(&staging, &output);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let pitch = mapped.RowPitch as usize;
        let data =
            std::slice::from_raw_parts(mapped.pData.cast::<u8>(), pitch * height as usize * 3 / 2);
        let mut values = Vec::new();
        for row in 0..height as usize * 3 / 2 {
            values.extend_from_slice(&data[row * pitch..row * pitch + width as usize]);
        }
        context.Unmap(&staging, 0);
        for row in 0..height as usize {
            for x in 0..width as usize {
                let expected = if x < 20 {
                    16u8
                } else if x < 42 {
                    126
                } else {
                    235
                };
                assert!(
                    values[row * width as usize + x].abs_diff(expected) <= 2,
                    "Y mismatch at {x},{row}: {}",
                    values[row * width as usize + x]
                );
            }
        }
        assert!(
            values[(width * height) as usize..]
                .iter()
                .all(|&value| value.abs_diff(128) <= 2),
            "UV must be neutral for grayscale"
        );
        Ok(())
    }
}
pub(crate) fn active_outputs() -> Result<Vec<(IDXGIAdapter1, IDXGIOutput1, DXGI_OUTPUT_DESC)>> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut outputs = Vec::new();
        for i in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(i) else {
                break;
            };
            for j in 0.. {
                let Ok(output) = adapter.EnumOutputs(j) else {
                    break;
                };
                let desc = output.GetDesc()?;
                if desc.AttachedToDesktop.as_bool() {
                    outputs.push((adapter.clone(), output.cast()?, desc));
                }
            }
        }
        Ok(outputs)
    }
}
pub fn monitor_names() -> Vec<String> {
    active_outputs()
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(i, (adapter, _, desc))| {
            let name = String::from_utf16_lossy(&desc.DeviceName)
                .trim_end_matches('\0')
                .to_string();
            let r = desc.DesktopCoordinates;
            let description = unsafe { adapter.GetDesc1() }
                .ok()
                .map(|d| String::from_utf16_lossy(&d.Description))
                .unwrap_or_default();
            let mut identity = format!("{description} {name}");
            use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
            for index in 0.. {
                let mut monitor = DISPLAY_DEVICEW {
                    cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
                    ..Default::default()
                };
                if !unsafe {
                    EnumDisplayDevicesW(
                        windows::core::PCWSTR(desc.DeviceName.as_ptr()),
                        index,
                        &mut monitor,
                        0,
                    )
                }
                .as_bool()
                {
                    break;
                }
                identity.push_str(&String::from_utf16_lossy(&monitor.DeviceString));
                identity.push_str(&String::from_utf16_lossy(&monitor.DeviceID));
            }
            let identity = identity.to_lowercase();
            let virtual_display = [
                "virtual display",
                "iddsample",
                "mtt",
                "parsec virtual",
                "indirect display",
            ]
            .iter()
            .any(|term| identity.contains(term));
            format!(
                "Monitor {} - {}x{}{}",
                i + 1,
                r.right - r.left,
                r.bottom - r.top,
                if virtual_display { " (Virtual)" } else { "" }
            )
        })
        .collect()
}

pub(crate) fn selected_index(
    outputs: &[(IDXGIAdapter1, IDXGIOutput1, DXGI_OUTPUT_DESC)],
) -> Result<usize> {
    let live = ACTIVE_MONITOR.load(Ordering::Acquire);
    if live < outputs.len() {
        return Ok(live);
    }
    let args: Vec<String> = crate::cli_args().to_vec();
    let requested = args
        .windows(2)
        .find(|pair| pair[0] == "--monitor")
        .map(|pair| pair[1].parse::<usize>())
        .transpose()
        .map_err(|_| Error::new(E_INVALIDARG, "invalid monitor index"))?;
    let index = requested
        .or_else(|| {
            outputs.iter().position(|(_, _, desc)| {
                let r = desc.DesktopCoordinates;
                r.left <= 0 && r.top <= 0 && r.right > 0 && r.bottom > 0
            })
        })
        .unwrap_or(0);
    if index >= outputs.len() {
        return Err(Error::new(
            DXGI_ERROR_NOT_FOUND,
            "selected monitor is not active",
        ));
    }
    Ok(index)
}
pub(crate) static ACTIVE_MONITOR: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(usize::MAX);
pub(crate) fn monitor_info() -> Option<(u8, u8)> {
    let outputs = active_outputs().ok()?;
    let index = selected_index(&outputs).ok()?;
    Some((u8::try_from(index).ok()?, u8::try_from(outputs.len()).ok()?))
}
pub fn selected_rect() -> Option<RECT> {
    let outputs = active_outputs().ok()?;
    let index = selected_index(&outputs).ok()?;
    Some(outputs[index].2.DesktopCoordinates)
}
