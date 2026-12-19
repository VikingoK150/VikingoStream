use std::{
    net::UdpSocket,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::Result,
    Win32::{Media::Audio::*, System::Com::*},
};
pub struct AudioStream {
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl AudioStream {
    pub fn start(socket: Arc<UdpSocket>, target: crate::engine::Destinations) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let worker = thread::spawn(move || {
            if let Err(error) = capture(socket, target, flag) {
                eprintln!("[host-audio] {error}");
            }
        });
        Self {
            stop,
            worker: Some(worker),
        }
    }
}
impl Drop for AudioStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
fn capture(
    socket: Arc<UdpSocket>,
    target: crate::engine::Destinations,
    stop: Arc<AtomicBool>,
) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let result = (|| -> Result<()> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let endpoint = select_endpoint(&enumerator)?;
            let client: IAudioClient = endpoint.Activate(CLSCTX_ALL, None)?;
            let format = WAVEFORMATEX {
                wFormatTag: 1,
                nChannels: 2,
                nSamplesPerSec: 48000,
                nAvgBytesPerSec: 192000,
                nBlockAlign: 4,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                200000,
                0,
                &format,
                None,
            )?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            println!("[host-audio] WASAPI loopback active");
            let start = Instant::now();
            let mut seq = 0u32;
            let mut pending = Vec::new();
            let mut last_packet = Instant::now();
            let result = (|| -> Result<()> {
                while !stop.load(Ordering::Relaxed) {
                    while capture.GetNextPacketSize()? > 0 {
                        let mut data = std::ptr::null_mut();
                        let mut frames = 0;
                        let mut flags = 0;
                        capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                        let len = frames as usize * 4;
                        if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                            pending.resize(pending.len() + len, 0);
                        } else {
                            pending.extend_from_slice(std::slice::from_raw_parts(data, len));
                        }
                        capture.ReleaseBuffer(frames)?;
                        while pending.len() >= vikingo_proto::audio::PCM_BYTES {
                            let pcm: [u8; 960] = pending[..960].try_into().unwrap();
                            let packet = vikingo_proto::audio::packet(
                                seq,
                                start.elapsed().as_micros() as u64,
                                &pcm,
                            );
                            let _ = crate::engine::fanout(&socket, &packet, &target);
                            seq = seq.wrapping_add(1);
                            pending.drain(..960);
                            last_packet = Instant::now();
                        }
                    }
                    // The loopback endpoint may stop providing packets when no application
                    // plays audio. Keep the receiving clock alive with silent PCM.
                    if last_packet.elapsed() >= Duration::from_millis(20) && pending.is_empty() {
                        let silence = [0u8; 960];
                        for _ in 0..4 {
                            let packet = vikingo_proto::audio::packet(
                                seq,
                                start.elapsed().as_micros() as u64,
                                &silence,
                            );
                            let _ = crate::engine::fanout(&socket, &packet, &target);
                            seq = seq.wrapping_add(1);
                        }
                        last_packet = Instant::now();
                    }
                    thread::sleep(Duration::from_millis(2));
                }
                Ok(())
            })();
            let _ = client.Stop();
            result
        })();
        CoUninitialize();
        result
    }
}

fn select_endpoint(enumerator: &IMMDeviceEnumerator) -> Result<IMMDevice> {
    use windows::{
        core::{Error, GUID},
        Win32::{
            Foundation::{E_INVALIDARG, PROPERTYKEY},
            System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc},
        },
    };
    let args: Vec<String> = crate::cli_args().to_vec();
    let Some(name) = args
        .windows(2)
        .find(|pair| pair[0] == "--audio-device")
        .map(|pair| &pair[1])
    else {
        return unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) };
    };
    unsafe {
        let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let key = PROPERTYKEY {
            fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
            pid: 14,
        };
        for i in 0..devices.GetCount()? {
            let device = devices.Item(i)?;
            let store = device.OpenPropertyStore(STGM_READ)?;
            let mut value = store.GetValue(&key)?;
            let text = PropVariantToStringAlloc(&value);
            let _ = PropVariantClear(&mut value);
            if let Ok(text) = text {
                let friendly = text.to_string().unwrap_or_default();
                CoTaskMemFree(Some(text.0.cast()));
                if friendly.eq_ignore_ascii_case(name) {
                    return Ok(device);
                }
            }
        }
    }
    Err(Error::new(
        E_INVALIDARG,
        format!("audio endpoint not found: {name}"),
    ))
}
