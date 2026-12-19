# Repository Guidelines

## Project Overview & Contract

VikingoStream is a low-latency LAN and E2E remote streaming workspace (Rust 2021 for Windows/VPS servers plus pure Java 17 native Android/Android TV client and host). Read `SPEC_LOCK.md` and `ROADMAP.md` before changing architecture or transport.

- `crates/vikingo-proto`: control messages, UDP headers (`VKU1`), Annex B H.264/HEVC framing/reassembly, PCM audio packets, input/gamepad serialization, X25519 + HKDF-SHA256 + ChaCha20-Poly1305 E2E crypto (`VKE1`/`VKH1`/`VKR1`), reliable UDP control channel, rendezvous/remote cascade (`LAN -> P2P -> RELAY`), `.vikingo` profiles, and `vikingo://v1/...` links.
- `crates/vikingo-host`: TCP/UDP multi-client server (up to 4 concurrent players), native DXGI/D3D11/Media Foundation encoder (`D3D11_BGRA_TO_NV12_SHADER` BT.709 Studio + `CBR`, FFmpeg AMF fallback), shared WASAPI loopback, `SendInput` injection, 14 cursor shapes, shared clipboard, optional remote mic playback, and up to 4 virtual ViGEm Xbox 360 targets with rumble.
- `crates/vikingo-client`: Media Foundation `HW_D3D11` decoder (`D3D11_NV12_SHADER` BT.709), 2-buffer swapchain with VSync, WASAPI render + optional mic capture, Win32/Raw Input + immersion mode, native HID DualShock 4/DualSense + statically linked `gilrs`, overlays, silent reconnect, and network quality indicator.
- `crates/vikingo-app`: single portable Windows executable `VikingoStream.exe` unifying Host and Client with embedded WebView2 Apple Dark Graphite UI (`crates/web_ui.rs`, `crates/cloud_ui.rs`, `crates/windows_product.rs`, `crates/launcher/`), diagonal `Host | Cliente` selector, System Tray, startup-with-Windows, `.vikingo`/`vikingo://` associations, and GitHub Releases updater.
- `crates/vikingo-rendezvous`: lightweight UDP rendezvous, STUN public endpoint discovery, P2P hole punching, and blind E2E relay (`VKR1`) for Ubuntu 24.04 VPS (`217.216.66.240:38810/udp`).
- `crates/vikingo-cloud`: Axum + SQLite (`bundled`) + Argon2id accounts, 30-day sessions, cloud host sync, default VPS auto-configuration, hybrid short codes (temp 15 min / permanent) with live Host approval, and rate limiting behind Caddy HTTPS (`https://stream.vikingonet.com`).
- `android/`: single pure Java 17 APK (`VikingoStream-Android.apk`, `com.vikingonet.vikingostream`) for phones, tablets, and Android TV (`LAUNCHER` + `LEANBACK_LAUNCHER`), zero Gradle/NDK/external JARs, compiled via `android/build-apk.ps1`. v2.6 ships Client mode; v2.7 adds unified Host mode (`MediaProjection` + `MediaCodec` + `AccessibilityService`).

## Android Toolchain Paths

- JDK: `Z:\Android Studio\jbr\bin\javac.exe` (`--release 17`), `java.exe`, `keytool.exe`
- Android SDK: `C:\Users\vespa\AppData\Local\Android\Sdk`
  - Platform: `platforms\android-36\android.jar`
  - Build Tools: `build-tools\36.0.0` (`aapt2.exe`, `d8.bat`, `zipalign.exe`, `apksigner.bat`)
  - ADB: `platform-tools\adb.exe`
  - Emulator: `emulator\emulator.exe`
- Existing AVD: `Tecno_Camon_50_Ultra`. When `adb devices` is empty, launch it with `emulator.exe -avd Tecno_Camon_50_Ultra -no-snapshot-load` and wait until `adb shell getprop sys.boot_completed` returns `1`. Stop cleanly with `adb emu kill`.

## Agent Execution Rules

- Complete assigned stages sequentially and report concrete blockers.
- Keep `VikingoStream.exe` portable: `+crt-static`, `windows_subsystem = "windows"`, zero external DLLs (no `WebView2Loader.dll`, `vcruntime140.dll`, or FFmpeg bundled for client use).
- Preserve the Stage 1 `--mode load-test` and authenticated handshake (both direct LAN and E2E remote).
- No mDNS/broadcast discovery, no WebRTC, and no host Windows network/firewall/VPN configuration changes.
- Never commit secrets, `.ini`, `.vikingo`, `.db`, `cloud_*_session.json`, `android/build/`, `android/*.keystore`, or `android/*.jks`.
- Use PowerShell 5.1 syntax (`;` and check `$LASTEXITCODE`, never `&&`).

## Technical Invariants

- Video uses UDP payloads up to `1140` bytes (`MAX_UDP_PAYLOAD`, sized for E2E encryption without MTU fragmentation), 4 MB socket buffers, 300-frame native GOP (30-frame FFmpeg fallback), a 2-frame UDP reorder window, and native host pacing at requested FPS.
- Host native pipeline uses `NATIVE_DXGI_MF` with `D3D11_BGRA_TO_NV12_SHADER` (BT.709 Studio), `CBR`, and a 6-texture NV12 pool. Never sleep or spin in the FFmpeg stdout reader; drain it and send immediately.
- Client keeps a 2-buffer swapchain with `IDXGIDevice1::SetMaximumFrameLatency(1)`, VSync enabled by default, `HW_D3D11` decode with `D3D11_NV12_SHADER` (BT.709), decodes contiguous frames and renders the latest available surface with an emergency queue limit of 16.
- On loss or overflow resynchronize at a keyframe. Never restart FFmpeg for `RequestKeyframe`. Request keyframes directly via `ICodecAPI` with 120 ms client cooldown. Keep Windows timer resolution at 1 ms during streaming processes.
- Audio is PCM stereo 48 kHz/16 bit, 5 ms blocks, with a 20 ms target and 35 ms maximum ring buffer.
- Keyboard events use reliable control (TCP in LAN, `ControlReliable` over E2E UDP); mouse/gamepad use UDP. Release held input and neutralize/unplug virtual controllers on session termination or kick.
- Manual fixed bitrate stays the default; adaptive bitrate is opt-in with configurable floor.
- Hotkeys use `Shift+F1/F2/F3/F4/F12` and `F11` (never bind `Ctrl+Alt+Q`, which conflicts with `AltGr+Q` = `@`).

## Build, Test and Verification

- Windows/Rust: run `cargo fmt --all`, `cargo test`, and `cargo build --release` from the workspace root. Verify `dumpbin /dependents` shows zero external DLLs on `target\release\VikingoStream.exe`.
- Linux servers: verify with `cargo check -p vikingo-cloud -p vikingo-rendezvous --target x86_64-unknown-linux-gnu`.
- Android: build/sign with `android\build-apk.ps1`, verify with `apksigner.bat verify --verbose`, `aapt2.exe dump badging`, and run `android\tests\run.ps1` for real Java <-> Rust interoperability.
- Benchmark with `--bench-secs 5` and confirm `ffmpeg_remaining=0` and zero residual test processes. Report FPS, RTT, Mbps, `dec_ms`, `ren_ms`, `q`, `drop`, `loss_pct`, audio buffer/underruns, and gamepad status.
- Use four-space Rust indentation, `snake_case` functions and modules, `PascalCase` types, and `UPPERCASE` constants.
