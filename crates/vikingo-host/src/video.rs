use std::io::{self, Read};
use std::net::UdpSocket;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use vikingo_proto::video::{split_frame_to_chunks, AnnexBSplitter};

pub(crate) static FRAME_ID: AtomicU32 = AtomicU32::new(0);

pub struct VideoStream {
    child: Arc<Mutex<Child>>,
    worker: Option<JoinHandle<()>>,
}
impl VideoStream {
    pub fn start(
        socket: Arc<UdpSocket>,
        addr: crate::engine::Destinations,
        fps: u8,
        bitrate: u8,
        width: u32,
        height: u32,
    ) -> io::Result<Self> {
        if fps == 0 || bitrate == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "fps and bitrate must be positive",
            ));
        }
        let args: Vec<String> = crate::cli_args().to_vec();
        let monitor = args
            .windows(2)
            .find(|pair| pair[0] == "--monitor")
            .and_then(|pair| pair[1].parse::<usize>().ok())
            .unwrap_or(0);
        let fps = fps.to_string();
        let rate = format!("{bitrate}M");
        let chocolatey = std::env::var_os("ChocolateyInstall")
            .map(std::path::PathBuf::from)
            .map(|root| root.join("lib/ffmpeg/tools/ffmpeg/bin/ffmpeg.exe"))
            .filter(|path| path.is_file());
        let executable = chocolatey
            .as_deref()
            .unwrap_or_else(|| std::path::Path::new("ffmpeg"));
        let mut child = Command::new(executable)
            .creation_flags(0x08000000)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-fflags",
                "nobuffer",
                "-flags",
                "low_delay",
                "-max_delay",
                "0",
                "-threads",
                "1",
                "-filter_threads",
                "1",
                "-init_hw_device",
                "d3d11va=dx11",
                "-filter_hw_device",
                "dx11",
                "-f",
                "lavfi",
                "-i",
                &format!("ddagrab=framerate={fps}:output_idx={monitor}"),
                "-vf",
                &format!("hwdownload,format=bgra,scale={width}:{height}:out_color_matrix=bt709:out_range=tv,format=nv12"),
                "-fps_mode",
                "cfr",
                "-r",
                &fps,
                "-c:v",
                "h264_amf",
                "-colorspace",
                "bt709",
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-color_range",
                "tv",
                "-profile:v",
                "high",
                "-usage",
                "ultralowlatency",
                "-rc",
                "vbr_latency",
                "-latency",
                "true",
                "-async_depth",
                "1",
                "-preanalysis",
                "false",
                "-vbaq",
                "false",
                "-filler_data",
                "false",
                "-b:v",
                &rate,
                "-maxrate",
                &rate,
                "-bufsize",
                "2M",
                "-g",
                "30",
                "-bf",
                "0",
                "-header_spacing",
                "30",
                "-forced_idr",
                "true",
                "-force_key_frames",
                "expr:gte(n,n_forced*30)",
                "-aud",
                "true",
                "-frame_skipping",
                "false",
                "-f",
                "h264",
                "-flush_packets",
                "1",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut stdout = child.stdout.take().unwrap();
        let child = Arc::new(Mutex::new(child));
        let worker = thread::spawn(move || {
            let mut splitter = AnnexBSplitter::default();
            let mut buf = [0u8; 65536];
            let start = Instant::now();
            let mut tick = start;
            let mut frames = 0u64;
            let mut bytes = 0u64;
            let mut keys = 0u64;
            loop {
                let n = match stdout.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                for (frame, key) in splitter.push(&buf[..n]) {
                    let seq = FRAME_ID.fetch_add(1, Ordering::Relaxed);
                    let chunks =
                        split_frame_to_chunks(seq, start.elapsed().as_micros() as u64, key, &frame);
                    let pace = chunks.len() > 8;
                    for (i, packet) in chunks.iter().enumerate() {
                        if let Err(e) = crate::engine::fanout(&socket, packet, &addr) {
                            eprintln!("[host-video] UDP send: {e}");
                        }
                        if pace && i % 4 == 3 {
                            thread::yield_now();
                        }
                    }
                    frames += 1;
                    bytes += frame.len() as u64;
                    keys += u64::from(key);
                    if tick.elapsed() >= Duration::from_secs(1) {
                        let elapsed = tick.elapsed().as_secs_f64();
                        println!(
                            "[host-video] encoder_mode=FFMPEG_AMF fps={:.2} mbps={:.2} keyframes={} avg_frame_kb={:.2}",
                            frames as f64 / elapsed,
                            bytes as f64 * 8.0 / elapsed / 1_000_000.0,
                            keys,
                            bytes as f64 / frames as f64 / 1024.0
                        );
                        tick = Instant::now();
                        frames = 0;
                        bytes = 0;
                        keys = 0;
                    }
                }
            }
        });
        Ok(Self {
            child,
            worker: Some(worker),
        })
    }
    pub fn stop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Drop for VideoStream {
    fn drop(&mut self) {
        self.stop();
    }
}

pub enum Backend {
    Native(crate::video_native::NativeStream),
    Ffmpeg(VideoStream),
}
impl Backend {
    pub fn codec(&self) -> u8 {
        match self {
            Self::Native(s) => s.codec,
            Self::Ffmpeg(_) => 0,
        }
    }
    pub fn start(
        socket: Arc<UdpSocket>,
        addr: crate::engine::Destinations,
        fps: u8,
        bitrate: u8,
        width: u32,
        height: u32,
        codec: u8,
    ) -> io::Result<Self> {
        let args: Vec<String> = crate::cli_args().to_vec();
        let mode = args
            .windows(2)
            .find(|a| a[0] == "--encoder")
            .map(|a| a[1].as_str())
            .unwrap_or("auto");
        if fps == 0 || bitrate == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "fps and bitrate must be positive",
            ));
        }
        if mode == "auto" || mode == "native" {
            match crate::video_native::NativeStream::start(
                socket.clone(),
                addr.clone(),
                fps,
                bitrate,
                width,
                height,
                codec,
            ) {
                Ok(native) => return Ok(Self::Native(native)),
                Err(e) => {
                    eprintln!(
                        "[host-video] native initialization failed HRESULT=0x{:08X}: {e}",
                        e.code().0 as u32
                    );
                    if mode == "native" {
                        return Err(io::Error::other(e));
                    }
                }
            }
        } else if mode != "ffmpeg" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "--encoder must be auto, native or ffmpeg",
            ));
        }
        Ok(Self::Ffmpeg(VideoStream::start(
            socket, addr, fps, bitrate, width, height,
        )?))
    }
    pub fn set_bitrate(&self, value: u8) {
        if let Self::Native(stream) = self {
            stream.set_bitrate(value);
        } else {
            eprintln!("[host-video] dynamic bitrate unavailable in FFmpeg backend");
        }
    }
    pub fn request_keyframe(&self) {
        match self {
            Self::Native(stream) => stream.request_keyframe(),
            Self::Ffmpeg(_stream) => {
                println!("[host-video] keyframe requested; waiting for next GOP")
            }
        }
    }
}
