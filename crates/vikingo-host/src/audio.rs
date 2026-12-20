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
            let format = WAVEFORMATEX {
                wFormatTag: 1,
                nChannels: 2,
                nSamplesPerSec: 48000,
                nAvgBytesPerSec: 192000,
                nBlockAlign: 4,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let initialize = |client: &IAudioClient| {
                client.Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK
                        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    200000,
                    0,
                    &format,
                    None,
                )
            };
            let pid = crate::cli_args()
                .windows(2)
                .find(|pair| pair[0] == "--audio-pid")
                .and_then(|pair| pair[1].parse::<u32>().ok())
                .unwrap_or(0);
            let process_handle = if pid != 0 {
                match SelectedProcess::open(pid) {
                    Ok(process) => Some(process),
                    Err(error) => {
                        eprintln!("[host-audio] PID {pid} no disponible: {error}; usando sistema completo");
                        None
                    }
                }
            } else {
                None
            };
            let process_client = if process_handle.is_some() {
                match activate_process(pid).and_then(|client| {
                    initialize(&client)?;
                    let capture: IAudioCaptureClient = client.GetService()?;
                    client.Start()?;
                    Ok((client, capture))
                }) {
                    Ok(client) => {
                        println!("[host-audio] WASAPI Process Loopback active pid={pid}");
                        Some(client)
                    }
                    Err(error) => {
                        eprintln!("[host-audio] Process Loopback no disponible: {error}; usando sistema completo");
                        None
                    }
                }
            } else {
                None
            };
            let process_active = process_client.is_some();
            let (client, capture) = match process_client {
                Some(client) => client,
                None => {
                    let enumerator: IMMDeviceEnumerator =
                        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                    let endpoint = select_endpoint(&enumerator)?;
                    let client: IAudioClient = endpoint.Activate(CLSCTX_ALL, None)?;
                    initialize(&client)?;
                    let capture: IAudioCaptureClient = client.GetService()?;
                    client.Start()?;
                    println!("[host-audio] WASAPI loopback active");
                    (client, capture)
                }
            };

            let start = Instant::now();
            let mut seq = 0u32;
            let mut pending = Vec::new();
            let mut last_packet = Instant::now();
            let result = (|| -> Result<()> {
                while !stop.load(Ordering::Relaxed) {
                    if process_active
                        && process_handle.as_ref().is_some_and(SelectedProcess::exited)
                    {
                        return Err(windows::core::Error::from_hresult(
                            windows::Win32::Foundation::E_FAIL,
                        ));
                    }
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
                    if last_packet.elapsed() >= Duration::from_millis(20)
                        && (process_active || pending.is_empty())
                    {
                        pending.clear();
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
            if process_active && result.is_err() {
                eprintln!("[host-audio] Process Loopback finalizado; enviando silencio seguro");
                while !stop.load(Ordering::Relaxed) {
                    let packet = vikingo_proto::audio::packet(
                        seq,
                        start.elapsed().as_micros() as u64,
                        &[0; 960],
                    );
                    let _ = crate::engine::fanout(&socket, &packet, &target);
                    seq = seq.wrapping_add(1);
                    thread::sleep(Duration::from_millis(5));
                }
                return Ok(());
            }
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

#[windows::core::implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
struct ActivationComplete(std::sync::mpsc::Sender<()>);

impl IAgileObject_Impl for ActivationComplete_Impl {}
impl IActivateAudioInterfaceCompletionHandler_Impl for ActivationComplete_Impl {
    fn ActivateCompleted(
        &self,
        _: windows::core::Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

struct SelectedProcess(windows::Win32::Foundation::HANDLE);
impl SelectedProcess {
    fn open(pid: u32) -> Result<Self> {
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid).map(Self) }
    }
    fn exited(&self) -> bool {
        use windows::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }
}
impl Drop for SelectedProcess {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

fn activate_process(pid: u32) -> Result<IAudioClient> {
    use std::mem::{size_of, ManuallyDrop};
    use windows::{
        core::Interface,
        Win32::{
            Foundation::E_FAIL,
            System::{Com::StructuredStorage::*, Variant::VT_BLOB},
        },
    };
    let params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    // PROPVARIANT owns its BLOB and frees it with PropVariantClear.
    let blob = unsafe { CoTaskMemAlloc(size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>()) }
        .cast::<AUDIOCLIENT_ACTIVATION_PARAMS>();
    if blob.is_null() {
        return Err(windows::core::Error::from_hresult(
            windows::Win32::Foundation::E_OUTOFMEMORY,
        ));
    }
    unsafe {
        blob.write(params);
    }
    let property = PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                        pBlobData: blob.cast(),
                    },
                },
            }),
        },
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler = ActivationComplete(tx).into();
    unsafe {
        let operation = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&property),
            &handler,
        )?;

        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|_| windows::core::Error::from_hresult(E_FAIL))?;

        let mut code = windows::core::HRESULT(0);
        let mut interface = None;
        operation.GetActivateResult(&mut code, &mut interface)?;
        code.ok()?;

        let interface = interface.ok_or_else(|| windows::core::Error::from_hresult(E_FAIL))?;
        interface.cast()
    }
}

pub fn applications() -> Vec<(u32, String)> {
    use windows::{
        core::{BOOL, PWSTR},
        Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*},
    };
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == GetCurrentProcessId() {
                return BOOL(1);
            }
            let mut title = [0u16; 512];
            let len = GetWindowTextW(hwnd, &mut title);
            if len <= 0 {
                return BOOL(1);
            }
            let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return BOOL(1);
            };
            let mut path = [0u16; 1024];
            let mut size = path.len() as u32;
            let ok = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &mut size,
            )
            .is_ok();
            let _ = CloseHandle(handle);
            if !ok {
                return BOOL(1);
            }
            let path = String::from_utf16_lossy(&path[..size as usize]);
            let exe = path.rsplit('\\').next().unwrap_or(&path);
            if exe.eq_ignore_ascii_case("VikingoStream.exe") {
                return BOOL(1);
            }
            let apps = &mut *(data.0 as *mut Vec<(u32, String)>);
            if !apps.iter().any(|(id, _)| *id == pid) {
                apps.push((
                    pid,
                    format!(
                        "{exe} - {}",
                        String::from_utf16_lossy(&title[..len as usize])
                    ),
                ));
            }
            BOOL(1)
        }
    }
    let mut apps: Vec<(u32, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(visit),
            LPARAM((&mut apps as *mut Vec<(u32, String)>) as isize),
        );
    }
    apps.sort_by(|a, b| a.1.cmp(&b.1));
    apps
}
