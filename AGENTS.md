# Repository Guidelines

## Project Overview & Contract

VikingoStream is a Windows-only, low-latency LAN streaming workspace in Rust 2021. Read SPEC_LOCK.md before changing architecture or transport. The current implementation includes video, PCM audio, keyboard/mouse, and gamepad.

- vikingo-proto: control messages, UDP headers, Annex B framing/reassembly, PCM audio packets, and input/gamepad serialization.
- vikingo-host: TCP/UDP server, native DXGI/D3D11/Media Foundation encoder with FFmpeg DXGI/AMF fallback, WASAPI loopback, SendInput injection, ViGEm Xbox 360 target.
- vikingo-client: single portable executable using Media Foundation, D3D11, WASAPI render, Win32/Raw Input and statically linked gilrs.

## Agent Execution Rules

- Complete assigned stages sequentially and report concrete blockers.
- Keep the client portable. No external DLLs or FFmpeg on the client.
- Preserve the Stage 1 load-test and authenticated TCP handshake.
- No mDNS, WebRTC, relays or network/firewall/VPN configuration changes.
- Use PowerShell 5.1 syntax and check LASTEXITCODE.

## Technical Invariants

Video uses UDP payloads up to 1200 bytes, 4 MB socket buffers, 300-frame native GOP (30-frame FFmpeg fallback), a two-frame UDP reorder window, and native host pacing at requested FPS. Never sleep or spin in the FFmpeg stdout reader; drain it and send immediately. Keep the client swapchain at two buffers with IDXGIDevice1::SetMaximumFrameLatency(1). The client decodes contiguous frames and renders the latest available surface, with an emergency queue limit of 16. On loss or overflow resynchronize at a keyframe. Never restart FFmpeg for RequestKeyframe. Request keyframes directly through the native encoder ICodecAPI with 120 ms client cooldown. Reuse an NV12 texture pool and keep Windows timer resolution at 1 ms during the processes.

Audio is PCM stereo 48 kHz/16 bit, 5 ms blocks, with a 20 ms target and 35 ms maximum ring buffer. Keyboard events use TCP; mouse/gamepad use UDP. Release held input and neutralize/unplug the virtual controller on session termination.

## Build, Test and Verification

Run cargo fmt --all, cargo test, and cargo build --release from the workspace root. See README.md for startup flags. Benchmark with --bench-secs 5 and confirm FFmpeg exits. Report FPS, RTT, Mbps, dec_ms, ren_ms, q, drop, loss_pct, audio buffer/underruns and gamepad status. Hardware and visual checks require a compatible Windows endpoint and physical controller. Use four-space Rust indentation, snake_case functions and modules, PascalCase types and uppercase constants.
