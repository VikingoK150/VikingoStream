#![cfg_attr(not(test), windows_subsystem = "windows")]

mod audio;
#[path = "../../clipboard_common.rs"]
mod clipboard;
mod cursor;
mod gamepad;
mod input;
#[path = "../../mic_common.rs"]
mod mic;
mod ui;
#[path = "../../ui_common.rs"]
mod ui_common;
mod video;
mod video_native;
#[path = "../../web_ui.rs"]
mod web_ui;
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use vikingo_proto::{
    ControlMsg, UdpHeader, UdpKind, DEFAULT_PORT, MAX_UDP_PAYLOAD, UDP_HEADER_LEN,
};

fn parse_args() -> (String, String) {
    let mut bind = format!("0.0.0.0:{DEFAULT_PORT}");
    let mut token = "vikingo-lan".to_string();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => {
                if let Some(v) = args.next() {
                    bind = v;
                }
            }
            "--token" => {
                if let Some(v) = args.next() {
                    token = v;
                }
            }
            _ => {}
        }
    }
    (bind, token)
}

fn handle_client(
    mut stream: TcpStream,
    expected_token: &str,
    udp_sock: Arc<UdpSocket>,
    client_udp: Arc<Mutex<Option<SocketAddr>>>,
    input: Arc<Mutex<Option<input::Injector>>>,
    active_peer: Arc<Mutex<Option<std::net::IpAddr>>>,
    gamepad: Arc<Mutex<Option<gamepad::GamepadTarget>>>,
    mic_queue: Arc<Mutex<Option<Arc<Mutex<std::collections::VecDeque<u8>>>>>>,
) {
    let _ = stream.set_nodelay(true);
    let peer = stream.peer_addr().ok();
    println!("[host] TCP connection from {:?}", peer);

    let req = match ControlMsg::read_from(&mut stream) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("[host] handshake read error: {e}");
            return;
        }
    };

    let (token, client_name) = match req {
        ControlMsg::HandshakeReq { token, client_name } => (token, client_name),
        _ => {
            eprintln!("[host] unexpected first message");
            return;
        }
    };

    if token != expected_token {
        let _ = ControlMsg::HandshakeAck {
            accepted: false,
            udp_port: 0,
            reason: "invalid token".into(),
        }
        .write_to(&mut stream);
        eprintln!("[host] rejected client '{client_name}': invalid token");
        return;
    }

    *client_udp.lock().unwrap() = None;
    *active_peer.lock().unwrap() = peer.map(|p| p.ip());
    let udp_port = udp_sock
        .local_addr()
        .map(|a| a.port())
        .unwrap_or(DEFAULT_PORT);
    if let Err(e) = (ControlMsg::HandshakeAck {
        accepted: true,
        udp_port,
        reason: "ok".into(),
    })
    .write_to(&mut stream)
    {
        *active_peer.lock().unwrap() = None;
        eprintln!("[host] failed to send ack: {e}");
        return;
    }
    println!("[host] authenticated client '{client_name}'");

    let mut video: Option<video::Backend> = None;
    let clipboard_enabled = !std::env::args().any(|arg| arg == "--no-clipboard");
    let mut clipboard: Option<clipboard::ClipboardSession> = None;
    let mut cursor: Option<cursor::CursorSession> = None;
    let writer = Arc::new(Mutex::new(
        stream.try_clone().expect("clone control socket"),
    ));
    let _ = writer
        .lock()
        .unwrap()
        .set_write_timeout(Some(Duration::from_millis(500)));
    if !std::env::args().any(|arg| arg == "--no-input") {
        *input.lock().unwrap() = Some(input::Injector::new());
    }
    let mut audio = None;
    let mut mic_session = None;
    let audio_enabled = !std::env::args().any(|arg| arg == "--no-audio");
    loop {
        match ControlMsg::read_from(&mut stream) {
            Ok(ControlMsg::StartLoadTest {
                target_mbps,
                duration_secs,
            }) => {
                let target_addr = *client_udp.lock().unwrap();
                let Some(addr) = target_addr else {
                    eprintln!(
                        "[host] cannot start load test: no UDP Ping received from client yet"
                    );
                    continue;
                };
                run_udp_load_test(&udp_sock, addr, target_mbps, duration_secs);
            }
            Ok(ControlMsg::StartVideo {
                fps, bitrate_mbps, ..
            }) => {
                video.take();
                if clipboard_enabled && clipboard.is_none() {
                    clipboard = Some(clipboard::ClipboardSession::start(writer.clone()));
                }
                if cursor.is_none() && !std::env::args().any(|arg| arg == "--no-input") {
                    cursor = Some(cursor::CursorSession::start(writer.clone()));
                }
                if let Some(addr) = *client_udp.lock().unwrap() {
                    match video::Backend::start(Arc::clone(&udp_sock), addr, fps, bitrate_mbps) {
                        Ok(v) => {
                            video = Some(v);
                        }
                        Err(e) => eprintln!("[host-video] failed to start: {e}"),
                    }
                } else {
                    eprintln!("[host-video] no UDP ping received");
                }
            }
            Ok(ControlMsg::StartAudio {
                sample_rate: 48000,
                channels: 2,
                frame_ms: 5,
            }) if audio_enabled => {
                audio.take();
                if let Some(addr) = *client_udp.lock().unwrap() {
                    audio = Some(audio::AudioStream::start(udp_sock.clone(), addr));
                }
            }
            Ok(ControlMsg::ClipboardText { text }) => {
                if let Some(clipboard) = clipboard.as_ref() {
                    let _ = clipboard.incoming.send(text);
                }
            }
            Ok(ControlMsg::SetBitrate { bitrate_mbps }) => {
                if let Some(video) = video.as_ref() {
                    video.set_bitrate(bitrate_mbps);
                }
            }
            Ok(ControlMsg::StartMic {
                sample_rate: 48000,
                channels: 1,
                frame_ms: 5,
            }) => {
                mic_session.take();
                mic_queue.lock().unwrap().take();
                let args: Vec<String> = std::env::args().collect();
                if let Some(name) = args
                    .windows(2)
                    .find(|pair| pair[0] == "--mic-output-device")
                    .map(|pair| pair[1].clone())
                    .filter(|name| !name.is_empty())
                {
                    let queue = Arc::new(Mutex::new(std::collections::VecDeque::new()));
                    *mic_queue.lock().unwrap() = Some(queue.clone());
                    mic_session = Some(mic::MicSession::playback(name, queue));
                }
            }
            Ok(ControlMsg::StopMic) => {
                mic_session.take();
                mic_queue.lock().unwrap().take();
            }
            Ok(ControlMsg::StopAudio) => {
                audio.take();
            }
            Ok(ControlMsg::KeyEvent {
                scancode,
                extended,
                pressed,
            }) => {
                if let Some(injector) = input.lock().unwrap().as_mut() {
                    injector.key(scancode, extended, pressed);
                }
            }
            Ok(ControlMsg::StopVideo) => {
                cursor.take();
                clipboard.take();
                input.lock().unwrap().take();
                gamepad.lock().unwrap().take();
                video.take();
            }
            Ok(ControlMsg::RequestKeyframe) => {
                if let Some(video) = video.as_ref() {
                    video.request_keyframe();
                }
            }
            Ok(other) => {
                println!("[host] control msg: {:?}", other);
            }
            Err(e) => {
                input.lock().unwrap().take();
                gamepad.lock().unwrap().take();
                mic_queue.lock().unwrap().take();
                *client_udp.lock().unwrap() = None;
                *active_peer.lock().unwrap() = None;
                println!("[host] client disconnected: {e}");
                break;
            }
        }
    }
}

fn run_udp_load_test(sock: &UdpSocket, addr: SocketAddr, target_mbps: u32, duration_secs: u32) {
    println!("[host] starting UDP load test -> {addr} at {target_mbps} Mbps for {duration_secs}s");
    let pkt_size = UDP_HEADER_LEN + MAX_UDP_PAYLOAD;
    let mut pkt = vec![0xABu8; pkt_size];
    let bytes_per_sec = (target_mbps as f64) * 1_000_000.0 / 8.0;
    let pkts_per_sec = bytes_per_sec / (pkt_size as f64);
    let interval = Duration::from_secs_f64(1.0 / pkts_per_sec);

    let start = Instant::now();
    let total_dur = Duration::from_secs(duration_secs as u64);
    let mut next_send = start;
    let mut seq: u32 = 0;
    let mut sec_start = start;
    let mut sec_bytes: u64 = 0;

    while start.elapsed() < total_dur {
        let now = Instant::now();
        if now < next_send {
            let rem = next_send - now;
            if rem > Duration::from_micros(1500) {
                thread::sleep(rem - Duration::from_micros(500));
            }
            while Instant::now() < next_send {
                std::hint::spin_loop();
            }
        }
        next_send += interval;

        let hdr = UdpHeader {
            kind: UdpKind::LoadTest,
            flags: 0,
            chunk_idx: 0,
            chunk_count: 1,
            seq_or_frame: seq,
            timestamp_us: start.elapsed().as_micros() as u64,
        };
        let _ = hdr.encode(&mut pkt[..UDP_HEADER_LEN]);
        if sock.send_to(&pkt, addr).is_ok() {
            sec_bytes += pkt_size as u64;
        }
        seq = seq.wrapping_add(1);

        if sec_start.elapsed() >= Duration::from_secs(1) {
            let mbps = (sec_bytes as f64 * 8.0) / (sec_start.elapsed().as_secs_f64() * 1_000_000.0);
            println!("[host] tx_mbps={mbps:.2} seq={seq}");
            sec_start = Instant::now();
            sec_bytes = 0;
        }
    }
    println!("[host] UDP load test finished, total_packets={seq}");
}

fn main() {
    ui_common::attach_cli_console();
    let _timer = TimerResolution::new();
    if std::env::args().len() == 1 {
        if let Err(error) = web_ui::run(
            true,
            video_native::monitor_names(),
            mic::endpoint_names(false),
            Some(|| vigem_client::Client::connect().is_ok()),
            None,
        ) {
            web_ui::runtime_error(error.as_ref());
            if let Err(e) = ui::run() {
                eprintln!("{e}");
            }
        }
        return;
    }
    if std::env::args().any(|arg| arg == "--list-monitors") {
        for monitor in video_native::monitor_names() {
            println!("{monitor}");
        }
        return;
    }
    let vps_config = match vikingo_proto::remote::Config::from_args() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("[host-vps] {error}");
            std::process::exit(1);
        }
    };
    let (bind, token) = parse_args();
    let tcp = TcpListener::bind(&bind).expect("failed to bind TCP");
    let udp = Arc::new(UdpSocket::bind(&bind).expect("failed to bind UDP"));
    socket2::SockRef::from(&*udp)
        .set_send_buffer_size(4 * 1024 * 1024)
        .expect("failed to set UDP send buffer");
    println!("[host] VikingoStream Host Stage 1 listening on {bind} (TCP+UDP)");

    let client_udp: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));
    let input = Arc::new(Mutex::new(None::<input::Injector>));
    let input_rx = input.clone();
    let mic_queue: Arc<Mutex<Option<Arc<Mutex<std::collections::VecDeque<u8>>>>>> =
        Arc::new(Mutex::new(None));
    let mic_rx = mic_queue.clone();
    let gamepad = Arc::new(Mutex::new(None::<gamepad::GamepadTarget>));
    let pad_rx = gamepad.clone();
    let pad_enabled = !std::env::args().any(|arg| arg == "--no-gamepad");
    let active_peer = Arc::new(Mutex::new(None));
    let peer_rx = active_peer.clone();
    let udp_rx = Arc::clone(&udp);
    let client_udp_rx = Arc::clone(&client_udp);

    thread::spawn(move || {
        let mut buf = [0u8; 2048];
        let mut resp = [0u8; UDP_HEADER_LEN];
        let mut pad_failed = false;
        loop {
            if let Ok((len, src)) = udp_rx.recv_from(&mut buf) {
                if let Ok(hdr) = UdpHeader::decode(&buf[..len]) {
                    if hdr.kind == UdpKind::MicPcm && *client_udp_rx.lock().unwrap() == Some(src) {
                        if let (Some(queue), Some((_seq, pcm))) = (
                            mic_rx.lock().unwrap().as_ref(),
                            vikingo_proto::v11::mic_unpack(&buf[..len]),
                        ) {
                            let mut queue = queue.lock().unwrap();
                            queue.extend(pcm);
                            if queue.len() > 3360 {
                                let excess = queue.len() - 1920;
                                queue.drain(..excess);
                            }
                        }
                    }
                    if hdr.kind == UdpKind::InputState
                        && *client_udp_rx.lock().unwrap() == Some(src)
                    {
                        if let Some(value) =
                            vikingo_proto::input::InputState::decode(&buf[UDP_HEADER_LEN..len])
                        {
                            if let vikingo_proto::input::InputState::Gamepad(report) = value {
                                if pad_enabled && !pad_failed {
                                    let mut pad = pad_rx.lock().unwrap();
                                    if pad.is_none() {
                                        match gamepad::GamepadTarget::new(udp_rx.clone(), src) {
                                            Ok(target) => *pad = Some(target),
                                            Err(e) => {
                                                eprintln!(
                                                    "[host-gamepad] ViGEmBus unavailable: {e}"
                                                );
                                                pad_failed = true;
                                            }
                                        }
                                    }
                                    if let Some(target) = pad.as_mut() {
                                        target.update(report);
                                    }
                                }
                            } else if let Some(injector) = input_rx.lock().unwrap().as_mut() {
                                injector.input(value);
                            }
                        }
                    }
                    if hdr.kind == UdpKind::Ping {
                        if *peer_rx.lock().unwrap() != Some(src.ip()) {
                            continue;
                        }
                        let mut endpoint = client_udp_rx.lock().unwrap();
                        if endpoint.is_some() && *endpoint != Some(src) {
                            continue;
                        }
                        *endpoint = Some(src);
                        drop(endpoint);
                        let pong = UdpHeader {
                            kind: UdpKind::Pong,
                            flags: hdr.flags,
                            chunk_idx: hdr.chunk_idx,
                            chunk_count: hdr.chunk_count,
                            seq_or_frame: hdr.seq_or_frame,
                            timestamp_us: hdr.timestamp_us,
                        };
                        if pong.encode(&mut resp).is_ok() {
                            let _ = udp_rx.send_to(&resp, src);
                        }
                    }
                }
            }
        }
    });

    let shutdown = Arc::new(std::sync::atomic::AtomicBool::new(false));
    if let Some(config) = vps_config {
        let mut backend = match tcp.local_addr() {
            Ok(addr) => addr,
            Err(error) => {
                eprintln!("[host-vps] {error}");
                return;
            }
        };
        if backend.ip().is_unspecified() {
            backend.set_ip(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
        }
        if let Err(error) = vikingo_proto::remote::start_host(
            config,
            token.clone(),
            backend,
            ui_common::local_ips(),
        ) {
            eprintln!("[host-vps] No se pudo iniciar el registro VPS: {error}");
            return;
        }
    }
    let active_stream = Arc::new(Mutex::new(None::<TcpStream>));
    if std::env::args().any(|arg| arg == "--ui-stop-stdin") {
        let flag = shutdown.clone();
        let active = active_stream.clone();
        thread::spawn(move || {
            let mut line = String::new();
            let _ = std::io::stdin().read_line(&mut line);
            flag.store(true, std::sync::atomic::Ordering::Release);
            if let Some(stream) = active.lock().unwrap().as_ref() {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        });
        tcp.set_nonblocking(true)
            .expect("failed to configure listener");
    }
    while !shutdown.load(std::sync::atomic::Ordering::Acquire) {
        match tcp.accept() {
            Ok((stream, _)) => {
                *active_stream.lock().unwrap() = stream.try_clone().ok();
                if shutdown.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
                let _ = stream.set_nonblocking(false);
                handle_client(
                    stream,
                    &token,
                    udp.clone(),
                    client_udp.clone(),
                    input.clone(),
                    active_peer.clone(),
                    gamepad.clone(),
                    mic_queue.clone(),
                );
                active_stream.lock().unwrap().take();
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20))
            }
            Err(e) => eprintln!("[host] accept error: {e}"),
        }
    }
}

struct TimerResolution(bool);
impl TimerResolution {
    fn new() -> Self {
        Self(unsafe { windows::Win32::Media::timeBeginPeriod(1) == 0 })
    }
}
impl Drop for TimerResolution {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                let _ = windows::Win32::Media::timeEndPeriod(1);
            }
        }
    }
}
