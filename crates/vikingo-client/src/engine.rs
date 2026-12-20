use crate::*;
use std::net::{TcpStream, UdpSocket};
use std::time::{Duration, Instant};
use vikingo_proto::{ControlMsg, UdpHeader, UdpKind, DEFAULT_PORT, UDP_HEADER_LEN};

fn android_host_flags(reason: &str) -> (bool, bool) {
    (reason.contains("android"), reason.contains("viewonly"))
}

#[test]
fn android_view_only_handshake() {
    assert_eq!(android_host_flags("ok:android:viewonly"), (true, true));
    assert_eq!(android_host_flags("ok:android"), (true, false));
    assert_eq!(android_host_flags("ok:123"), (false, false));
}

fn client_name() -> String {
    format!(
        "VikingoStream/2.5:{} [monitor-v2.8]",
        std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Cliente".into())
    )
}
fn parse_args() -> (String, String, u32, u32) {
    let mut host = format!("192.168.0.150:{DEFAULT_PORT}");
    let mut token = "vikingo-lan".to_string();
    let mut mbps = 30u32;
    let mut secs = 10u32;
    let mut args = crate::cli_args().iter().cloned();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--host" => {
                if let Some(v) = args.next() {
                    host = v;
                }
            }
            "--token" => {
                if let Some(v) = args.next() {
                    token = v;
                }
            }
            "--mbps" => {
                if let Some(v) = args.next().and_then(|s| s.parse().ok()) {
                    mbps = v;
                }
            }
            "--secs" => {
                if let Some(v) = args.next().and_then(|s| s.parse().ok()) {
                    secs = v;
                }
            }
            _ => {}
        }
    }
    (host, token, mbps, secs)
}

fn load_test() {
    let (host, token, mbps, secs) = parse_args();
    println!("[client] connecting to {host}...");
    let mut tcp = TcpStream::connect(&host).expect("failed to connect TCP");
    let _ = tcp.set_nodelay(true);

    ControlMsg::HandshakeReq {
        token,
        client_name: client_name(),
    }
    .write_to(&mut tcp)
    .expect("failed to send handshake");

    let ack = ControlMsg::read_from(&mut tcp).expect("failed to read handshake ack");
    let (udp_port, cookie) = match ack {
        ControlMsg::HandshakeAck {
            accepted: true,
            udp_port,
            reason,
        } => (
            udp_port,
            reason
                .strip_prefix("ok:")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0),
        ),
        ControlMsg::HandshakeAck {
            accepted: false,
            reason,
            ..
        } => {
            panic!("handshake rejected: {reason}");
        }
        _ => panic!("unexpected ack"),
    };
    println!("[client] handshake OK, host UDP port={udp_port}");

    let host_ip = tcp.peer_addr().unwrap().ip();
    let udp = UdpSocket::bind("0.0.0.0:0").expect("failed to bind local UDP");
    udp.connect((host_ip, udp_port))
        .expect("failed to connect UDP");
    udp.set_read_timeout(Some(Duration::from_millis(500)))
        .unwrap();

    // Measure RTT with 20 pings
    let mut rtts_ms = Vec::with_capacity(20);
    let mut ping_buf = [0u8; UDP_HEADER_LEN];
    let mut recv_buf = [0u8; 2048];
    let t0 = Instant::now();
    for seq in 0..20u32 {
        let seq = if rtts_ms.is_empty() { cookie } else { seq };
        let sent_us = t0.elapsed().as_micros() as u64;
        let hdr = UdpHeader {
            kind: UdpKind::Ping,
            flags: 0,
            chunk_idx: 0,
            chunk_count: 1,
            seq_or_frame: seq,
            timestamp_us: sent_us,
        };
        hdr.encode(&mut ping_buf).unwrap();
        let _ = udp.send(&ping_buf);
        if let Ok(n) = udp.recv(&mut recv_buf) {
            if let Ok(pong) = UdpHeader::decode(&recv_buf[..n]) {
                if pong.kind == UdpKind::Pong && pong.seq_or_frame == seq {
                    let rtt_ms =
                        (t0.elapsed().as_micros() as u64 - pong.timestamp_us) as f64 / 1000.0;
                    rtts_ms.push(rtt_ms);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    if rtts_ms.is_empty() {
        eprintln!("[client] ERROR: 0/20 UDP Pongs received (firewall/UDP blocked)");
        return;
    }
    let min_rtt = rtts_ms.iter().copied().fold(f64::INFINITY, f64::min);
    let max_rtt = rtts_ms.iter().copied().fold(0.0, f64::max);
    let avg_rtt = rtts_ms.iter().sum::<f64>() / rtts_ms.len() as f64;
    println!(
        "[client] UDP RTT ({}/20): min={min_rtt:.2} ms | avg={avg_rtt:.2} ms | max={max_rtt:.2} ms",
        rtts_ms.len()
    );

    // Start UDP load test
    println!("[client] requesting {mbps} Mbps UDP load test for {secs}s...");
    ControlMsg::StartLoadTest {
        target_mbps: mbps,
        duration_secs: secs,
    }
    .write_to(&mut tcp)
    .expect("failed to request load test");

    udp.set_read_timeout(Some(Duration::from_millis(1200)))
        .unwrap();
    let test_start = Instant::now();
    let mut sec_start = test_start;
    let mut sec_bytes: u64 = 0;
    let mut total_pkts: u64 = 0;
    let mut expected_seq: u32 = 0;
    let mut lost_pkts: u64 = 0;

    while test_start.elapsed() < Duration::from_secs(secs as u64 + 2) {
        match udp.recv(&mut recv_buf) {
            Ok(n) => {
                if let Ok(hdr) = UdpHeader::decode(&recv_buf[..n]) {
                    if hdr.kind == UdpKind::LoadTest {
                        if hdr.seq_or_frame > expected_seq {
                            lost_pkts += (hdr.seq_or_frame - expected_seq) as u64;
                        }
                        expected_seq = hdr.seq_or_frame.wrapping_add(1);
                        total_pkts += 1;
                        sec_bytes += n as u64;
                    }
                }
            }
            Err(_) => break,
        }
        if sec_start.elapsed() >= Duration::from_secs(1) {
            let rx_mbps =
                (sec_bytes as f64 * 8.0) / (sec_start.elapsed().as_secs_f64() * 1_000_000.0);
            let total_seen = total_pkts + lost_pkts;
            let loss_pct = if total_seen > 0 {
                (lost_pkts as f64 / total_seen as f64) * 100.0
            } else {
                0.0
            };
            println!("[client] rx_mbps={rx_mbps:.2} pkts={total_pkts} loss_pct={loss_pct:.3}%");
            sec_start = Instant::now();
            sec_bytes = 0;
        }
    }

    let total_seen = total_pkts + lost_pkts;
    let loss_pct = if total_seen > 0 {
        (lost_pkts as f64 / total_seen as f64) * 100.0
    } else {
        100.0
    };
    println!("[client] RESULT: received={total_pkts} lost={lost_pkts} loss_pct={loss_pct:.3}%");
}

pub fn run_cli(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    CLI_ARGS
        .set(args.to_vec())
        .map_err(|_| "CLI already initialized")?;
    let _timer = TimerResolution::new();
    unsafe {
        use windows::Win32::UI::HiDpi::*;
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let args: Vec<String> = crate::cli_args().to_vec();
    let vsync = !args.iter().any(|arg| arg == "--no-vsync");
    let option = |name: &str| {
        args.windows(2)
            .find(|p| p[0] == name)
            .map(|p| p[1].as_str())
    };
    match option("--mode").unwrap_or("video") {
        "load-test" => {
            load_test();
            Ok(())
        }
        "video" => run_video(
            option("--host").unwrap_or("192.168.0.150:38800"),
            option("--token").unwrap_or("vikingo-lan"),
            option("--fps").unwrap_or("60").parse()?,
            option("--bitrate").unwrap_or("40").parse()?,
            option("--bench-secs").map(str::parse).transpose()?,
            vsync,
        ),
        _ => Err("invalid mode".into()),
    }
}
#[derive(Default)]
struct Queue {
    frames: std::collections::VecDeque<(Vec<u8>, bool, u32)>,
    waiting: bool,
    network_loss: bool,
    dropped: u64,
    lost: u64,
    packets: u64,
    bytes: u64,
    rtt: f64,
    last_video: Option<Instant>,
}
fn run_video(
    host: &str,
    token: &str,
    fps: u8,
    bitrate: u8,
    bench: Option<u64>,
    vsync: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = crate::cli_args().to_vec();
    if args.iter().any(|arg| arg == "--adaptive-bitrate") {
        let floor = args
            .windows(2)
            .find(|pair| pair[0] == "--min-bitrate")
            .map(|pair| pair[1].parse::<u8>())
            .transpose()?
            .unwrap_or(20);
        if floor == 0 || floor > bitrate {
            return Err("min-bitrate must be positive and no greater than bitrate".into());
        }
    }
    let device = renderer::create_device()?;
    let mut renderer = if bench.is_none() {
        Some(renderer::Renderer::new(device.clone(), vsync)?)
    } else {
        None
    };
    let mut connected_once = false;
    let mut retries = 0;
    loop {
        match run_session(
            host,
            token,
            fps,
            bitrate,
            bench,
            vsync,
            &device,
            &mut renderer,
            &mut connected_once,
            &mut retries,
        ) {
            Ok(()) => return Ok(()),
            Err(error)
                if bench.is_some()
                    || !connected_once
                    || retries == 5
                    || error.to_string().starts_with("handshake rejected")
                    || error.to_string() == "expulsado por el Host" =>
            {
                return Err(error)
            }
            Err(error) => {
                eprintln!("[client] reconnecting: {error}");
                retries += 1;
                let message = format!("Reconectando ({retries}/5)...");
                if let Some(r) = renderer.as_mut() {
                    r.notify(&message);
                }
                let until = Instant::now() + Duration::from_secs(retries);
                while Instant::now() < until {
                    if let Some(r) = renderer.as_mut() {
                        r.set_title(&message);
                        r.set_hud(&message);
                        if !r.pump_messages(None) {
                            return Ok(());
                        }
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }
}
fn run_session(
    host: &str,
    token: &str,
    fps: u8,
    bitrate: u8,
    bench: Option<u64>,
    vsync: bool,
    device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
    renderer: &mut Option<renderer::Renderer>,
    connected_once: &mut bool,
    retries: &mut u64,
) -> Result<(), Box<dyn std::error::Error>> {
    use std::net::ToSocketAddrs;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    };
    use vikingo_proto::video::FrameReassembler;
    let remote = vikingo_proto::remote::Config::parse(crate::cli_args())?
        .map(|config| vikingo_proto::remote::connect(&config, token, &ui_common::local_ips()))
        .transpose()?;
    let host = remote
        .as_ref()
        .map(|bridge| bridge.address.to_string())
        .unwrap_or_else(|| host.to_string());
    let transport = remote
        .as_ref()
        .map(|bridge| bridge.transport)
        .unwrap_or("LAN");
    println!(
        "[client-video] transport={transport} e2e={}",
        remote.is_some()
    );
    let address = host
        .to_socket_addrs()?
        .next()
        .ok_or("host address unavailable")?;
    let mut tcp = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
    tcp.set_nodelay(true)?;
    tcp.set_read_timeout(Some(Duration::from_secs(2)))?;
    tcp.set_write_timeout(Some(Duration::from_millis(750)))?;
    ControlMsg::HandshakeReq {
        token: token.into(),
        client_name: client_name(),
    }
    .write_to(&mut tcp)?;
    let (udp_port, cookie, (android_host, android_view_only)) =
        match ControlMsg::read_from(&mut tcp)? {
            ControlMsg::HandshakeAck {
                accepted: true,
                udp_port,
                reason,
            } => (
                udp_port,
                reason
                    .strip_prefix("ok:")
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0),
                android_host_flags(&reason),
            ),
            other => return Err(format!("handshake rejected: {other:?}").into()),
        };
    tcp.set_read_timeout(None)?;
    let udp = UdpSocket::bind("0.0.0.0:0")?;
    socket2::SockRef::from(&udp).set_recv_buffer_size(4 * 1024 * 1024)?;
    udp.connect((tcp.peer_addr()?.ip(), udp_port))?;
    udp.set_read_timeout(Some(Duration::from_millis(100)))?;
    let start = Instant::now();
    let ping = |seq: u32| {
        let mut packet = [0; UDP_HEADER_LEN];
        UdpHeader {
            kind: UdpKind::Ping,
            flags: 0,
            chunk_idx: 0,
            chunk_count: 1,
            seq_or_frame: seq,
            timestamp_us: start.elapsed().as_micros() as u64,
        }
        .encode(&mut packet)?;
        udp.send(&packet)
    };
    let mut buffer = [0; 2048];
    let until = Instant::now() + Duration::from_secs(3);
    let initial = loop {
        ping(cookie)?;
        if let Ok(n) = udp.recv(&mut buffer) {
            let header = UdpHeader::decode(&buffer[..n])?;
            if header.kind == UdpKind::Pong {
                break header;
            }
        }
        if Instant::now() >= until {
            return Err("UDP handshake timeout".into());
        }
    };
    if initial.kind != UdpKind::Pong {
        return Err("expected initial pong".into());
    }
    let initial_rtt = start
        .elapsed()
        .as_micros()
        .saturating_sub(initial.timestamp_us as u128) as f64
        / 1000.0;
    let (width, height) = if crate::cli_args()
        .windows(2)
        .any(|p| p[0] == "--resolution" && p[1] == "720p")
    {
        (1280, 720)
    } else {
        (1920, 1080)
    };
    let wants_hevc = crate::cli_args()
        .windows(2)
        .any(|p| p[0] == "--codec" && p[1] == "hevc");
    let mut codec = 0;
    let mut decoder = if wants_hevc && cookie != 0 {
        match decoder::Decoder::hevc(width, height, fps as u32, device.clone()) {
            Ok(decoder) => {
                codec = 1;
                decoder
            }
            Err(error) => {
                eprintln!("[client-video] HEVC hardware unavailable; fallback H.264: {error}");
                decoder::Decoder::new(width, height, fps as u32, Some(device.clone()))?
            }
        }
    } else {
        decoder::Decoder::new(width, height, fps as u32, Some(device.clone()))?
    };
    if wants_hevc && cookie == 0 {
        eprintln!("[client-video] Host legacy; fallback H.264");
    }
    if codec == 1 {
        ControlMsg::StartVideoCodec {
            width: width as u16,
            height: height as u16,
            fps,
            bitrate_mbps: bitrate,
            codec,
        }
        .write_to(&mut tcp)?;
        tcp.set_read_timeout(Some(Duration::from_secs(8)))?;
        match ControlMsg::read_from(&mut tcp)? {
            ControlMsg::VideoCodec { codec: 1 } => {}
            ControlMsg::VideoCodec { codec: 0 } => {
                eprintln!("[client-video] Host HEVC unavailable; fallback H.264");
                decoder = decoder::Decoder::new(width, height, fps as u32, Some(device.clone()))?;
                codec = 0;
            }
            _ => return Err("invalid codec negotiation".into()),
        }
        tcp.set_read_timeout(None)?;
        ControlMsg::RequestKeyframe.write_to(&mut tcp)?;
    }
    println!("[client] decoder_mode={}", decoder.mode());
    let queue = Arc::new((
        Mutex::new(Queue {
            waiting: true,
            rtt: initial_rtt,
            ..Default::default()
        }),
        Condvar::new(),
    ));
    let stop = Arc::new(AtomicBool::new(false));
    let audio = if crate::cli_args().iter().any(|arg| arg == "--no-audio") {
        None
    } else {
        Some(audio::AudioOutput::start())
    };
    let gamepad = if crate::cli_args().iter().any(|arg| arg == "--no-gamepad") {
        None
    } else {
        Some(gamepad::GamepadSender::start(udp.try_clone()?))
    };
    let rumble = gamepad.as_ref().map(|pad| pad.rumble.clone());
    let audio_ring = audio.as_ref().map(|output| output.buffer.clone());
    if audio.is_some() {
        ControlMsg::StartAudio {
            sample_rate: 48000,
            channels: 2,
            frame_ms: 5,
        }
        .write_to(&mut tcp)?;
    }
    let args: Vec<String> = crate::cli_args().to_vec();
    let microphone = if args.iter().any(|arg| arg == "--mic") {
        ControlMsg::StartMic {
            sample_rate: 48000,
            channels: 1,
            frame_ms: 5,
        }
        .write_to(&mut tcp)?;
        let name = args
            .windows(2)
            .find(|pair| pair[0] == "--mic-device")
            .map(|pair| pair[1].clone());
        Some(mic::MicSession::capture(udp.try_clone()?, name))
    } else {
        None
    };
    let control = Arc::new(Mutex::new(tcp.try_clone()?));
    let clipboard = if args.iter().any(|arg| arg == "--no-clipboard") {
        None
    } else {
        Some(clipboard::ClipboardSession::start(control.clone()))
    };
    let incoming_clipboard = clipboard
        .as_ref()
        .map(|clipboard| clipboard.incoming.clone());
    let mut capture =
        if renderer.is_some() && !crate::cli_args().iter().any(|arg| arg == "--no-input") {
            Some(input::InputCapture::new(
                control.clone(),
                udp.try_clone()?,
                android_host,
            ))
        } else {
            None
        };
    let control_worker = control.clone();
    if !wants_hevc || codec == 0 {
        ControlMsg::StartVideo {
            width: width as u16,
            height: height as u16,
            fps,
            bitrate_mbps: bitrate,
        }
        .write_to(&mut *control.lock().unwrap())?;
    }
    let mut reader = tcp.try_clone()?;
    let disconnected = Arc::new(AtomicBool::new(false));
    let closed = disconnected.clone();
    let kicked = Arc::new(AtomicBool::new(false));
    let kicked_rx = kicked.clone();
    let cursor_shape = Arc::new(std::sync::atomic::AtomicU8::new(1));
    let cursor_rx = cursor_shape.clone();
    let (monitor_tx, monitor_rx) = std::sync::mpsc::channel();
    let reader_worker = std::thread::spawn(move || {
        while let Ok(message) = ControlMsg::read_from(&mut reader) {
            if message == ControlMsg::Kicked {
                kicked_rx.store(true, Ordering::Release);
                break;
            }
            if let ControlMsg::MonitorInfo { current, count } = &message {
                let _ = monitor_tx.send((*current, *count));
            }
            if let ControlMsg::CursorShape { kind } = &message {
                cursor_rx.store(*kind, Ordering::Relaxed);
            }
            if let ControlMsg::ClipboardText { text } = message {
                if let Some(incoming) = incoming_clipboard.as_ref() {
                    let _ = incoming.send(text);
                }
            }
        }
        closed.store(true, Ordering::Release);
    });
    *connected_once = true;
    if let Some(r) = renderer.as_mut() {
        r.set_android_host(android_host);
        r.connected(transport, remote.is_some());
        if android_view_only {
            r.notify("Solo ver: activa Accesibilidad en el teléfono para controlar");
        } else if wants_hevc && codec == 0 {
            r.notify("HEVC no disponible. Usando H.264.");
        }
    }
    let q = queue.clone();
    let done = stop.clone();
    let worker = std::thread::spawn(move || {
        let mut reassembler = FrameReassembler::default();
        let mut last_ping = Instant::now();
        let mut last_request = Instant::now() - Duration::from_secs(1);
        let mut seq = 1;
        let mut buffer = [0; 2048];
        while !done.load(Ordering::Relaxed) {
            if last_ping.elapsed() >= Duration::from_secs(1) {
                let mut packet = [0; UDP_HEADER_LEN];
                let _ = UdpHeader {
                    kind: UdpKind::Ping,
                    flags: 0,
                    chunk_idx: 0,
                    chunk_count: 1,
                    seq_or_frame: seq,
                    timestamp_us: start.elapsed().as_micros() as u64,
                }
                .encode(&mut packet);
                let _ = udp.send(&packet);
                seq += 1;
                last_ping = Instant::now();
            }
            let Ok(n) = udp.recv(&mut buffer) else {
                continue;
            };
            let Ok(h) = UdpHeader::decode(&buffer[..n]) else {
                continue;
            };
            if h.kind == UdpKind::GamepadRumble {
                if let (Some(rumble), Some(value)) =
                    (&rumble, vikingo_proto::v11::rumble_unpack(&buffer[..n]))
                {
                    *rumble.lock().unwrap() = Some(value);
                }
                continue;
            }
            if h.kind == UdpKind::AudioPcm {
                if let (Some(ring), Some((seq, pcm))) =
                    (&audio_ring, vikingo_proto::audio::unpack(&buffer[..n]))
                {
                    ring.lock().unwrap().push(seq, pcm);
                }
                continue;
            }
            let mut state = q.0.lock().unwrap();
            if h.kind == UdpKind::Pong {
                state.rtt = start
                    .elapsed()
                    .as_micros()
                    .saturating_sub(h.timestamp_us as u128) as f64
                    / 1000.0;
                continue;
            }
            if h.kind != UdpKind::VideoChunk {
                continue;
            }
            state.last_video = Some(Instant::now());
            state.packets += 1;
            state.bytes += n as u64;
            let prior = reassembler.frames_dropped;
            let frames = reassembler.push(&buffer[..n]);
            state.lost = reassembler.chunks_lost;
            if reassembler.frames_dropped > prior {
                state.dropped += reassembler.frames_dropped - prior + state.frames.len() as u64;
                state.frames.clear();
                state.waiting = true;
                state.network_loss = true;
            }
            for frame in frames {
                let (data, key, id) = (frame.data, frame.key, frame.id);
                if state.frames.len() == 16 {
                    state.dropped += state.frames.len() as u64;
                    state.frames.clear();
                    state.waiting = true;
                    state.network_loss = true;
                }
                if key {
                    state.waiting = false;
                    state.network_loss = false;
                }
                if !state.waiting {
                    state.frames.push_back((data, key, id));
                    q.1.notify_one();
                } else {
                    state.dropped += 1;
                    state.network_loss = true;
                }
            }
            let request = state.waiting
                && state.network_loss
                && last_request.elapsed() >= Duration::from_millis(120);
            drop(state);
            if request {
                let _ = ControlMsg::RequestKeyframe.write_to(&mut *control_worker.lock().unwrap());
                last_request = Instant::now();
            }
        }
    });
    let startup = Instant::now();
    let mut began = startup;
    let mut measuring = bench.is_none();
    let mut tick = began;
    let mut title_tick = began;
    let mut count = 0u64;
    let mut total = 0u64;
    let mut dec = 0.0;
    let mut total_dec = 0.0;
    let mut ren = 0.0;
    let mut total_ren = 0.0;
    let mut rendered = 0u64;
    let mut total_rendered = 0u64;
    let mut prev_bytes = 0;
    let mut res = (width, height);
    let mut last_decoded_id: Option<u32> = None;
    let adaptive = args.iter().any(|arg| arg == "--adaptive-bitrate");
    let floor = args
        .windows(2)
        .find(|pair| pair[0] == "--min-bitrate")
        .and_then(|pair| pair[1].parse::<u8>().ok())
        .unwrap_or(20)
        .max(1)
        .min(bitrate);
    let mut bitrate_policy = vikingo_proto::v11::AdaptiveBitrate::new(adaptive, bitrate, floor);
    let mut prev_packets = 0;
    let mut prev_lost = 0;
    let mut last_monitor = None;
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        while bench.map_or(true, |seconds| {
            !measuring || began.elapsed() < Duration::from_secs(seconds)
        }) {
            if !measuring && startup.elapsed() >= Duration::from_secs(10) {
                return Err("video startup timeout".into());
            }
            if let Some(r) = renderer.as_mut() {
                for (current, count) in monitor_rx.try_iter() {
                    if last_monitor.is_some_and(|old| old != current) {
                        r.notify(&format!("Monitor {}/{}", current + 1, count));
                    }
                    last_monitor = Some(current);
                    if let Some(input) = capture.as_mut() {
                        input.enable_monitor_switch(count);
                    }
                }
                if capture.is_some() {
                    r.set_host_cursor(cursor_shape.load(Ordering::Relaxed));
                }
                r.set_gamepad(
                    gamepad
                        .as_ref()
                        .is_some_and(|pad| pad.connected.load(Ordering::Relaxed)),
                );
                if !r.pump_messages(capture.as_mut()) {
                    break;
                }
            }
            let mut state = queue.0.lock().unwrap();
            if disconnected.load(Ordering::Acquire) {
                if kicked.load(Ordering::Acquire) {
                    return Err("expulsado por el Host".into());
                }
                return Err("TCP disconnected".into());
            }
            if bench.is_none()
                && state.last_video.unwrap_or(startup).elapsed() >= Duration::from_secs(3)
            {
                return Err("no video packets for 3 seconds".into());
            }
            if state.frames.is_empty() {
                state = queue
                    .1
                    .wait_timeout_while(state, Duration::from_millis(5), |s| s.frames.is_empty())
                    .unwrap()
                    .0;
            }
            // Decode every contiguous access unit, then present just the newest surface.
            // With VSync this lets a single flip catch up after network bursts or clock drift.
            let mut batch = std::mem::take(&mut state.frames);
            drop(state);
            let mut latest = None;
            while let Some((data, key, id)) = batch.pop_front() {
                if !key && last_decoded_id.map(|last| last.wrapping_add(1)) != Some(id) {
                    queue.0.lock().unwrap().dropped += 1;
                    continue;
                }
                last_decoded_id = Some(id);
                let t = Instant::now();
                let decoded = decoder.decode(&data)?;
                let elapsed = t.elapsed().as_secs_f64() * 1000.0;
                if let Some(frame) = decoded {
                    if !measuring {
                        measuring = true;
                        *retries = 0;
                        began = Instant::now();
                        tick = began;
                        title_tick = began;
                        println!(
                            "[client-video] startup_ms={:.2}",
                            startup.elapsed().as_secs_f64() * 1000.0
                        );
                    }
                    count += 1;
                    total += 1;
                    dec += elapsed;
                    total_dec += elapsed;
                    res = (frame.width, frame.height);
                    latest = Some(frame);
                }
            }
            if let (Some(r), Some(frame)) = (renderer.as_mut(), latest.as_ref()) {
                let t = Instant::now();
                r.render(frame)?;
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                ren += ms;
                total_ren += ms;
                rendered += 1;
                total_rendered += 1;
            }
            if measuring
                && (tick.elapsed() >= Duration::from_secs(1)
                    || title_tick.elapsed() >= Duration::from_millis(500))
            {
                let s = queue.0.lock().unwrap();
                let elapsed = tick.elapsed().as_secs_f64();
                let loss = 100.0 * s.lost as f64 / (s.packets + s.lost).max(1) as f64;
                let (aud_buf, aud_underruns, aud_active) = audio
                    .as_ref()
                    .map(|output| {
                        let b = output.buffer.lock().unwrap();
                        (b.milliseconds(), b.underruns, b.active)
                    })
                    .unwrap_or((0.0, 0, false));
                let line = format!("[client-video] decoder_mode={} vsync={} res={}x{} fps={:.2} mbps={:.2} rtt_ms={:.2} dec_ms={:.2} ren_ms={:.2} q={} drop={} loss_pct={:.2}% aud_buf_ms={:.2} aud_underruns={} audio={}", decoder.mode(),vsync,res.0,res.1,count as f64/elapsed,(s.bytes-prev_bytes) as f64*8.0/elapsed/1e6,s.rtt,dec/count.max(1) as f64,ren/rendered.max(1) as f64,s.frames.len(),s.dropped,loss,aud_buf,aud_underruns,aud_active);
                if title_tick.elapsed() >= Duration::from_millis(500) {
                    if let Some(r) = renderer.as_mut() {
                        let signal = vikingo_proto::v11::network_quality(s.rtt, loss);
                        r.set_title(&format!("[{transport}] [{signal}] {line}"));
                        r.set_hud(&format!("[{signal}] FPS {:.1}    Mbps {:.1}    RTT {:.1} ms    dec {:.1} ms    loss {:.2}%",count as f64/elapsed,(s.bytes-prev_bytes) as f64*8.0/elapsed/1e6,s.rtt,dec/count.max(1) as f64,loss));
                    }
                    title_tick = Instant::now();
                }
                if elapsed >= 1.0 {
                    println!("{line}");
                    let packets = s.packets.saturating_sub(prev_packets);
                    let lost = s.lost.saturating_sub(prev_lost);
                    prev_packets = s.packets;
                    prev_lost = s.lost;
                    if let Some(next) = bitrate_policy.sample(packets, lost) {
                        ControlMsg::SetBitrate { bitrate_mbps: next }
                            .write_to(&mut *control.lock().unwrap())?;
                        println!("[client-video] adaptive bitrate={next} Mbps");
                    }
                    prev_bytes = s.bytes;
                    count = 0;
                    dec = 0.0;
                    ren = 0.0;
                    rendered = 0;
                    tick = Instant::now();
                }
            }
        }
        Ok(())
    })();
    // Freeze measurements at the end of the presentation loop, before joining workers
    // or waiting for the clipboard polling interval.
    let elapsed = began.elapsed().as_secs_f64().max(f64::EPSILON);
    stop.store(true, Ordering::Release);
    let (bytes, rtt, queue_len, dropped, lost, packets) = {
        let s = queue.0.lock().unwrap();
        (s.bytes, s.rtt, s.frames.len(), s.dropped, s.lost, s.packets)
    };
    let (aud_buf, aud_underruns, aud_active, aud_packets) = audio
        .as_ref()
        .map(|output| {
            let b = output.buffer.lock().unwrap();
            (b.milliseconds(), b.underruns, b.active, b.packets)
        })
        .unwrap_or((0.0, 0, false, 0));
    let pad_connected = gamepad
        .as_ref()
        .is_some_and(|pad| pad.connected.load(Ordering::Relaxed));
    let _ = worker.join();
    drop(capture);
    drop(clipboard);
    if microphone.is_some() {
        let _ = ControlMsg::StopMic.write_to(&mut tcp);
    }
    drop(microphone);
    println!("[client-gamepad] connected={pad_connected}");
    drop(gamepad);
    if audio.is_some() {
        let _ = ControlMsg::StopAudio.write_to(&mut tcp);
    }
    let _ = ControlMsg::StopVideo.write_to(&mut tcp);
    let _ = tcp.shutdown(std::net::Shutdown::Both);
    let _ = reader_worker.join();
    println!("[client-video] summary decoder_mode={} vsync={} res={}x{} fps={:.2} mbps={:.2} rtt_ms={:.2} dec_ms={:.2} ren_ms={:.2} q={} drop={} loss_pct={:.2}% aud_buf_ms={:.2} aud_underruns={} audio={} aud_packets={} gamepad={}",decoder.mode(),vsync,res.0,res.1,total as f64/elapsed,bytes as f64*8.0/elapsed/1e6,rtt,total_dec/total.max(1) as f64,total_ren/total_rendered.max(1) as f64,queue_len,dropped,100.0*lost as f64/(packets+lost).max(1) as f64,aud_buf,aud_underruns,aud_active,aud_packets,pad_connected);
    result?;
    if bench.is_some() && total == 0 {
        return Err("no decoded video frames".into());
    }
    Ok(())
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
