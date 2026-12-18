use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use windows::{
    core::Result,
    Win32::{Media::Audio::*, System::Com::*},
};
#[derive(Default)]
pub struct AudioBuffer {
    samples: VecDeque<u8>,
    pub underruns: u64,
    pub packets: u64,
    pub active: bool,
    last_seq: Option<u32>,
}
impl AudioBuffer {
    pub fn push(&mut self, seq: u32, pcm: &[u8]) {
        if self
            .last_seq
            .is_some_and(|last| (seq.wrapping_sub(last) as i32) <= 0)
        {
            return;
        }
        self.last_seq = Some(seq);
        self.packets += 1;
        self.samples.extend(pcm);
        if self.samples.len() > 6720 {
            let excess = self.samples.len() - 3840;
            self.samples.drain(..excess);
        }
    }
    pub fn milliseconds(&self) -> f64 {
        self.samples.len() as f64 / 192.0
    }
}
pub struct AudioOutput {
    pub buffer: Arc<Mutex<AudioBuffer>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl AudioOutput {
    pub fn start() -> Self {
        let buffer = Arc::new(Mutex::new(AudioBuffer::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let ring = buffer.clone();
        let flag = stop.clone();
        let worker = thread::spawn(move || {
            if let Err(e) = play(ring.clone(), flag) {
                eprintln!("[client-audio] {e}");
            }
            ring.lock().unwrap().active = false;
        });
        Self {
            buffer,
            stop,
            worker: Some(worker),
        }
    }
}
impl Drop for AudioOutput {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
fn play(ring: Arc<Mutex<AudioBuffer>>, stop: Arc<AtomicBool>) -> Result<()> {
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
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                200000,
                0,
                &format,
                None,
            )?;
            let render: IAudioRenderClient = client.GetService()?;
            let capacity = client.GetBufferSize()?;
            ring.lock().unwrap().active = true;
            println!("[client-audio] WASAPI render active");
            while !stop.load(Ordering::Relaxed) && ring.lock().unwrap().samples.len() < 3840 {
                thread::sleep(Duration::from_millis(2));
            }
            client.Start()?;
            let result = (|| -> Result<()> {
                while !stop.load(Ordering::Relaxed) {
                    let frames = capacity.saturating_sub(client.GetCurrentPadding()?);
                    if frames > 0 {
                        let data = render.GetBuffer(frames)?;
                        let mut audio = ring.lock().unwrap();
                        let output = std::slice::from_raw_parts_mut(data, frames as usize * 4);
                        let mut missing = false;
                        for byte in output {
                            if let Some(value) = audio.samples.pop_front() {
                                *byte = value;
                            } else {
                                *byte = 0;
                                missing = true;
                            }
                        }
                        if missing {
                            audio.underruns += 1;
                        }
                        drop(audio);
                        render.ReleaseBuffer(frames, 0)?;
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
