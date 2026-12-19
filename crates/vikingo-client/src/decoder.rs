use std::{mem::ManuallyDrop, ptr};
use windows::{
    core::{Error, Interface, Result},
    Win32::{
        Foundation::{E_FAIL, RPC_E_CHANGED_MODE, VARIANT_TRUE},
        Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D},
        Media::MediaFoundation::*,
        System::{Com::*, Variant::*},
    },
};

pub struct HwSurface {
    pub texture: ID3D11Texture2D,
    pub subresource: u32,
    _sample: IMFSample,
}
pub struct DecodedFrame {
    pub hardware: Option<HwSurface>,
    pub width: u32,
    pub height: u32,
    pub surface_height: u32,
    pub stride: u32,
    pub nv12: Vec<u8>,
}
pub struct Decoder {
    transform: Option<IMFTransform>,
    manager: Option<IMFDXGIDeviceManager>,
    events: Option<IMFMediaEventGenerator>,
    ready: usize,
    uninitialize: bool,
    timestamp: i64,
    duration: i64,
    width: u32,
    height: u32,
    surface_height: u32,
    stride: u32,
}
impl Decoder {
    pub fn new(width: u32, height: u32, fps: u32, device: Option<ID3D11Device>) -> Result<Self> {
        if let Some(device) = device {
            match Self::initialize(width, height, fps, Some(device), 0) {
                Ok(decoder) => return Ok(decoder),
                Err(error) => eprintln!("[client] D3D11 decoder unavailable: {error}"),
            }
        }
        Self::initialize(width, height, fps, None, 0)
    }
    pub fn hevc(width: u32, height: u32, fps: u32, device: ID3D11Device) -> Result<Self> {
        Self::initialize(width, height, fps, Some(device), 1)
    }
    fn initialize(
        width: u32,
        height: u32,
        fps: u32,
        device: Option<ID3D11Device>,
        codec: u8,
    ) -> Result<Self> {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            if hr != RPC_E_CHANGED_MODE {
                hr.ok()?;
            }
            let uninitialize = hr.is_ok();
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                if uninitialize {
                    CoUninitialize();
                }
                return Err(e);
            }
            let mut decoder = Self {
                transform: None,
                manager: None,
                events: None,
                ready: 0,
                uninitialize,
                timestamp: 0,
                duration: 10_000_000 / fps as i64,
                width,
                height,
                surface_height: height,
                stride: width,
            };
            decoder.transform = Some(if codec == 1 {
                let input = MFT_REGISTER_TYPE_INFO {
                    guidMajorType: MFMediaType_Video,
                    guidSubtype: MFVideoFormat_HEVC,
                };
                let mut activates: *mut Option<IMFActivate> = ptr::null_mut();
                let mut count = 0;
                MFTEnumEx(
                    MFT_CATEGORY_VIDEO_DECODER,
                    MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
                    Some(&input),
                    None,
                    &mut activates,
                    &mut count,
                )?;
                let mut selected = None;
                for i in 0..count as usize {
                    if let Some(activation) = ptr::read(activates.add(i)) {
                        if selected.is_none() {
                            selected = activation.ActivateObject::<IMFTransform>().ok();
                        }
                    }
                }
                CoTaskMemFree(Some(activates.cast()));
                let transform = selected.ok_or_else(|| {
                    Error::new(MF_E_TOPO_CODEC_NOT_FOUND, "HEVC hardware unavailable")
                })?;
                if transform
                    .GetAttributes()?
                    .GetUINT32(&MF_TRANSFORM_ASYNC)
                    .unwrap_or(0)
                    != 0
                {
                    transform
                        .GetAttributes()?
                        .SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
                    decoder.events = Some(transform.cast()?);
                }
                transform
            } else {
                CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)?
            });
            if let Ok(api) = decoder.mft().cast::<ICodecAPI>() {
                let value = VARIANT {
                    Anonymous: VARIANT_0 {
                        Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                            vt: VT_BOOL,
                            wReserved1: 0,
                            wReserved2: 0,
                            wReserved3: 0,
                            Anonymous: VARIANT_0_0_0 {
                                boolVal: VARIANT_TRUE,
                            },
                        }),
                    },
                };
                let _ = api.SetValue(&CODECAPI_AVLowLatencyMode, &value);
            }
            if let Ok(attributes) = decoder.mft().GetAttributes() {
                let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
            }
            if let Some(device) = device {
                let mut token = 0;
                let mut manager = None;
                MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
                let manager = manager.unwrap();
                manager.ResetDevice(&device, token)?;
                decoder
                    .mft()
                    .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
                decoder.manager = Some(manager);
            }
            let input = MFCreateMediaType()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(
                &MF_MT_SUBTYPE,
                if codec == 1 {
                    &MFVideoFormat_HEVC
                } else {
                    &MFVideoFormat_H264
                },
            )?;
            input.SetUINT64(&MF_MT_FRAME_SIZE, ((width as u64) << 32) | height as u64)?;
            input.SetUINT64(&MF_MT_FRAME_RATE, ((fps as u64) << 32) | 1)?;
            input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            decoder.mft().SetInputType(0, &input, 0)?;
            decoder.select_nv12_output()?;
            decoder
                .mft()
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            decoder
                .mft()
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(decoder)
        }
    }
    fn mft(&self) -> &IMFTransform {
        self.transform.as_ref().unwrap()
    }
    pub fn mode(&self) -> &'static str {
        if self.manager.is_some() {
            "HW_D3D11"
        } else {
            "MF_NV12"
        }
    }
    fn select_nv12_output(&mut self) -> Result<()> {
        unsafe {
            for i in 0.. {
                let ty = self.mft().GetOutputAvailableType(0, i)?;
                if ty.GetGUID(&MF_MT_SUBTYPE)? != MFVideoFormat_NV12 {
                    continue;
                }
                self.mft().SetOutputType(0, &ty, 0)?;
                let size = ty.GetUINT64(&MF_MT_FRAME_SIZE)?;
                let surface_width = (size >> 32) as u32;
                self.surface_height = size as u32;
                self.width = surface_width;
                self.height = self.surface_height;
                let mut area = MFVideoArea::default();
                let bytes = std::slice::from_raw_parts_mut(
                    (&mut area as *mut MFVideoArea).cast::<u8>(),
                    std::mem::size_of::<MFVideoArea>(),
                );
                if ty
                    .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None)
                    .is_ok()
                    && area.Area.cx > 0
                    && area.Area.cy > 0
                {
                    self.width = area.Area.cx as u32;
                    self.height = area.Area.cy as u32;
                }
                self.stride = ty
                    .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                    .map(|v| (v as i32).unsigned_abs())
                    .unwrap_or(surface_width);
                return Ok(());
            }
            Err(Error::from_hresult(E_FAIL))
        }
    }
    pub fn decode(&mut self, annex_b: &[u8]) -> Result<Option<DecodedFrame>> {
        unsafe {
            let sample = MFCreateSample()?;
            let buffer = MFCreateMemoryBuffer(annex_b.len() as u32)?;
            let mut data = ptr::null_mut();
            buffer.Lock(&mut data, None, None)?;
            ptr::copy_nonoverlapping(annex_b.as_ptr(), data, annex_b.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(annex_b.len() as u32)?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(self.timestamp)?;
            sample.SetSampleDuration(self.duration)?;
            self.timestamp += self.duration;
            if self.events.is_some() {
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(100);
                let mut latest = None;
                while self.ready == 0 {
                    latest = self.poll_events()?.or(latest);
                    if std::time::Instant::now() > deadline {
                        return Err(Error::new(E_FAIL, "HEVC decoder input timeout"));
                    }
                    if self.ready == 0 {
                        std::thread::yield_now();
                    }
                }
                self.mft().ProcessInput(0, &sample, 0)?;
                self.ready -= 1;
                return Ok(self.poll_events()?.or(latest));
            }
            let mut latest = None;
            match self.mft().ProcessInput(0, &sample, 0) {
                Err(e) if e.code() == MF_E_NOTACCEPTING => {
                    latest = self.drain()?;
                    self.mft().ProcessInput(0, &sample, 0)?;
                }
                result => result?,
            }
            Ok(self.drain()?.or(latest))
        }
    }
    fn poll_events(&mut self) -> Result<Option<DecodedFrame>> {
        let events = self.events.clone().unwrap();
        let mut latest = None;
        unsafe {
            loop {
                match events.GetEvent(MF_EVENT_FLAG_NO_WAIT) {
                    Ok(event) => {
                        event.GetStatus()?.ok()?;
                        match event.GetType()? {
                            ty if ty == METransformNeedInput.0 as u32 => self.ready += 1,
                            ty if ty == METransformHaveOutput.0 as u32 => {
                                latest = self.drain()?.or(latest)
                            }
                            _ => {}
                        }
                    }
                    Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(latest),
                    Err(e) => return Err(e),
                }
            }
        }
    }
    fn drain(&mut self) -> Result<Option<DecodedFrame>> {
        let mut latest = None;
        unsafe {
            loop {
                let info = self.mft().GetOutputStreamInfo(0)?;
                let sample = if info.dwFlags
                    & ((MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0
                        | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32)
                    != 0
                {
                    None
                } else {
                    let sample = MFCreateSample()?;
                    sample.AddBuffer(&MFCreateMemoryBuffer(info.cbSize)?)?;
                    Some(sample)
                };
                let mut output = MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(sample),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                };
                let mut status = 0;
                let result =
                    self.mft()
                        .ProcessOutput(0, std::slice::from_mut(&mut output), &mut status);
                let sample = ManuallyDrop::take(&mut output.pSample);
                drop(ManuallyDrop::take(&mut output.pEvents));
                match result {
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        self.select_nv12_output()?;
                        continue;
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(latest),
                    result => result?,
                }
                let Some(sample) = sample else {
                    continue;
                };
                if self.manager.is_some() {
                    let buffer = sample.GetBufferByIndex(0)?.cast::<IMFDXGIBuffer>()?;
                    let mut texture = ptr::null_mut();
                    buffer.GetResource(&ID3D11Texture2D::IID, &mut texture)?;
                    let texture = ID3D11Texture2D::from_raw(texture);
                    let subresource = buffer.GetSubresourceIndex()?;
                    latest = Some(DecodedFrame {
                        hardware: Some(HwSurface {
                            texture,
                            subresource,
                            _sample: sample,
                        }),
                        width: self.width,
                        height: self.height,
                        surface_height: self.surface_height,
                        stride: self.stride,
                        nv12: Vec::new(),
                    });
                    if self.events.is_some() {
                        return Ok(latest);
                    }
                    continue;
                }
                let buffer = sample.ConvertToContiguousBuffer()?;
                let mut data = ptr::null_mut();
                let mut length = 0;
                buffer.Lock(&mut data, None, Some(&mut length))?;
                let nv12 = std::slice::from_raw_parts(data, length as usize).to_vec();
                buffer.Unlock()?;
                latest = Some(DecodedFrame {
                    hardware: None,
                    width: self.width,
                    height: self.height,
                    surface_height: self.surface_height,
                    stride: self.stride,
                    nv12,
                });
            }
        }
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        self.transform.take();
        self.manager.take();
        unsafe {
            let _ = MFShutdown();
            if self.uninitialize {
                CoUninitialize();
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn create_h264_decoder() {
        assert_eq!(
            Decoder::new(1920, 1080, 60, None).unwrap().mode(),
            "MF_NV12"
        );
    }
    #[test]
    fn decode_real_h264_frame() {
        decode_frames(None);
    }
    #[test]
    fn decode_real_h264_frame_hw() {
        decode_frames(Some(crate::renderer::create_device().unwrap()));
    }
    fn decode_frames(device: Option<ID3D11Device>) {
        let output = std::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=0.2:size=320x240:rate=30",
                "-frames:v",
                "5",
                "-c:v",
                "libx264",
                "-tune",
                "zerolatency",
                "-pix_fmt",
                "yuv420p",
                "-x264-params",
                "aud=1",
                "-f",
                "h264",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut splitter = vikingo_proto::video::AnnexBSplitter::default();
        let mut frames = splitter.push(&output.stdout);
        frames.extend(splitter.finish());
        let mut decoder = Decoder::new(320, 240, 30, device).unwrap();
        let mode = decoder.mode();
        let mut decoded = 0;
        for (au, _) in frames {
            if let Some(frame) = decoder.decode(&au).unwrap() {
                assert_eq!((frame.width, frame.height), (320, 240));
                assert_eq!(frame.hardware.is_some(), mode == "HW_D3D11");
                if frame.hardware.is_none() {
                    assert!(
                        frame.nv12.len() >= (frame.stride * frame.surface_height * 3 / 2) as usize
                    );
                }
                decoded += 1;
            }
        }
        assert!(decoded > 0);
    }
}
