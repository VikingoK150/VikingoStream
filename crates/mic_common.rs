#![allow(dead_code)] // Capture and playback are used by different executables.
use std::{
    collections::VecDeque,
    net::UdpSocket,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use vikingo_proto::v11::{mic_packet, MIC_BYTES};
use windows::{
    core::{Error, Result, GUID},
    Win32::{
        Foundation::{E_INVALIDARG, PROPERTYKEY},
        Media::Audio::*,
        System::Com::{
            StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
            *,
        },
    },
};
fn endpoint_name(device: &IMMDevice) -> Result<String> {
    unsafe {
        let key = PROPERTYKEY {
            fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
            pid: 14,
        };
        let store = device.OpenPropertyStore(STGM_READ)?;
        let mut var = store.GetValue(&key)?;
        let text = PropVariantToStringAlloc(&var);
        let _ = PropVariantClear(&mut var);
        let text = text?;
        let value = text.to_string();
        CoTaskMemFree(Some(text.0.cast()));
        Ok(value?)
    }
}
fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}
fn endpoint(flow: EDataFlow, name: Option<&str>) -> Result<IMMDevice> {
    unsafe {
        let devices = enumerator()?;
        let Some(name) = name.filter(|n| !n.is_empty()) else {
            return devices.GetDefaultAudioEndpoint(flow, eConsole);
        };
        let collection = devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        for i in 0..collection.GetCount()? {
            let device = collection.Item(i)?;
            if endpoint_name(&device)?.eq_ignore_ascii_case(name) {
                return Ok(device);
            }
        }
        Err(Error::new(
            E_INVALIDARG,
            format!("audio endpoint not found: {name}"),
        ))
    }
}
pub fn endpoint_names(capture: bool) -> Vec<String> {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let initialized = hr.is_ok();
        let result = (|| -> Result<Vec<String>> {
            let devices = enumerator()?.EnumAudioEndpoints(
                if capture { eCapture } else { eRender },
                DEVICE_STATE_ACTIVE,
            )?;
            let mut names = Vec::new();
            for i in 0..devices.GetCount()? {
                names.push(endpoint_name(&devices.Item(i)?)?);
            }
            Ok(names)
        })();
        if initialized {
            CoUninitialize();
        }
        result.unwrap_or_default()
    }
}
fn format() -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: 1,
        nChannels: 1,
        nSamplesPerSec: 48000,
        nAvgBytesPerSec: 96000,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    }
}
pub struct MicSession {
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl MicSession {
    fn spawn(work: impl FnOnce(Arc<AtomicBool>) -> Result<()> + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let worker = thread::spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                if let Err(e) = work(flag) {
                    eprintln!("[mic] {e}");
                }
                CoUninitialize();
            }
        });
        Self {
            stop,
            worker: Some(worker),
        }
    }
    pub fn capture(socket: UdpSocket, name: Option<String>) -> Self {
        Self::spawn(move |stop| unsafe {
            let client: IAudioClient =
                endpoint(eCapture, name.as_deref())?.Activate(CLSCTX_ALL, None)?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                200000,
                0,
                &format(),
                None,
            )?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            println!("[mic] capture active");
            let result = (|| -> Result<()> {
                let mut pending = VecDeque::new();
                let mut seq = 0;
                while !stop.load(Ordering::Acquire) {
                    while capture.GetNextPacketSize()? > 0 {
                        let mut data = std::ptr::null_mut();
                        let mut frames = 0;
                        let mut flags = 0;
                        capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                        let len = frames as usize * 2;
                        if data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                            pending.extend(std::iter::repeat_n(0, len));
                        } else {
                            pending.extend(std::slice::from_raw_parts(data, len));
                        }
                        capture.ReleaseBuffer(frames)?;
                        while pending.len() >= MIC_BYTES {
                            let mut pcm = [0; MIC_BYTES];
                            for byte in &mut pcm {
                                *byte = pending.pop_front().unwrap();
                            }
                            let _ = socket.send(&mic_packet(seq, &pcm));
                            seq = seq.wrapping_add(1);
                        }
                    }
                    thread::sleep(Duration::from_millis(2));
                }
                Ok(())
            })();
            let _ = client.Stop();
            result
        })
    }
    pub fn playback(name: String, queue: Arc<Mutex<VecDeque<u8>>>) -> Self {
        Self::spawn(move |stop| unsafe {
            let client: IAudioClient =
                endpoint(eRender, Some(&name))?.Activate(CLSCTX_ALL, None)?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                200000,
                0,
                &format(),
                None,
            )?;
            let render: IAudioRenderClient = client.GetService()?;
            let capacity = client.GetBufferSize()?;
            client.Start()?;
            println!("[mic] playback active: {name}");
            let result = (|| -> Result<()> {
                while !stop.load(Ordering::Acquire) {
                    let frames = capacity.saturating_sub(client.GetCurrentPadding()?);
                    if frames > 0 {
                        let data = render.GetBuffer(frames)?;
                        let out = std::slice::from_raw_parts_mut(data, frames as usize * 2);
                        let mut ring = queue.lock().unwrap();
                        for value in out {
                            *value = ring.pop_front().unwrap_or(0);
                        }
                        drop(ring);
                        render.ReleaseBuffer(frames, 0)?;
                    }
                    thread::sleep(Duration::from_millis(2));
                }
                Ok(())
            })();
            let _ = client.Stop();
            result
        })
    }
}
impl Drop for MicSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
