# VikingoStream - SPEC_LOCK (Contrato Tecnico)

**Estado:** Activo (actualizado a v2.7)
**Stack:** Rust 2021 (workspace Cargo: `vikingo-proto`, `vikingo-host`, `vikingo-client`, `vikingo-app`, `vikingo-rendezvous`, `vikingo-cloud`) + Java 17 puro nativo en `android/` (sin Gradle/NDK/JAR externos).
**Objetivo:** Streaming interactivo de baja latencia (1080p/720p, 30/60/120 FPS) en LAN directa y de forma remota E2E sin VPNs de terceros ni apertura de puertos en el router, entre Windows (Host/Cliente unificado) y Android / Android TV (Cliente v2.6, Host v2.7).

## Evolucion aprobada del alcance (v2.0 a v2.7)

Las restricciones originales de Etapa 1 (solo un lenguaje, solo LAN, sin relay, sin cuentas, sin multi-cliente, sin Android) fueron superadas formalmente por las versiones aprobadas en `ROADMAP.md`:

- **v2.0:** `vikingo-rendezvous` (STUN, P2P hole punching y relay ciego `VKR1` cifrado extremo a extremo con X25519 + HKDF-SHA256 + ChaCha20-Poly1305) en VPS propio (`217.216.66.240:38810/udp`). El VPS nunca puede descifrar video, audio ni entradas.
- **v2.2 / v2.2.1:** `vikingo-cloud` (cuentas Argon2id, sesiones de 30 dias, sincronizacion de hosts, autoconfiguracion de VPS y codigos cortos hibridos con aprobacion en vivo en el Host) en `https://stream.vikingonet.com`. El modo 100% offline LAN / `.vikingo` / `vikingo://` / QR permanece intacto.
- **v2.3:** App unica portable `VikingoStream.exe` (WebView2 estatico, `+crt-static`, sin consola negra, 0 DLLs externas) con selector diagonal `Host | Cliente`.
- **v2.4:** Multi-cliente cooperativo en el Host (hasta 4 jugadores simultaneos, 1 encoder GPU compartido, 1 captura WASAPI compartida, hasta 4 mandos virtuales Xbox 360 en ViGEmBus, permisos y expulsion en vivo).
- **v2.5:** System Tray, inicio con Windows, auto-actualizador desde GitHub Releases, presets de calidad (`LAN Ultra`, `Wi-Fi Remoto`, `Datos 4G`), 720p/1080p, 30/60/120 FPS, HEVC opcional con fallback a H.264, asociacion `.vikingo`/`vikingo://`, reconexion silenciosa, indicador de red y UI estilo Apple Grafito Oscuro.
- **v2.6:** Cliente nativo Android / Android TV en Java 17 puro (`VikingoStream-Android.apk`, `MediaCodec`, `AudioTrack`, mando Bluetooth/USB, aspecto 16:9 exacto, Modo Tactil y Modo Raton con cursor visual 1:1).
- **v2.7:** Modo Host en Android (`MediaProjection` + `MediaCodec` H.264 + `AccessibilityService` para control remoto real desde `VikingoStream.exe` en PC).

## Reglas duras vigentes (anti-deriva)

1. **Binarios portables en Windows:** Compilar siempre en `--release` con `+crt-static` y `windows_subsystem = "windows"` para que `VikingoStream.exe` no requiera DLLs externas ni FFmpeg en el cliente.
2. **Fuera de alcance:**
   - Sin descubrimiento mDNS/broadcast.
   - Sin WebRTC.
   - Sin modificar configuracion de red, firewall o VPN del host Windows.
   - Sin mezclar Python, Node, Electron o Gradle/AGP en el build.
3. **Bitrate manual fijo por defecto:** el modo adaptativo es opt-in y respeta un piso minimo configurable.
4. **Transporte por tipo de flujo (Puerto base UDP/TCP `38800`, VPS `38810/udp`, Cloud HTTPS `443`):**
   - **Control / Teclado:** TCP (`TCP_NODELAY`) en LAN clasico o `ControlReliable` sobre UDP cifrado en modo E2E, con handshake autenticado por token.
   - **Video:** UDP `VKU1` en chunks `<= 1140` bytes (`MAX_UDP_PAYLOAD`) con header propio (`kind`, `flags`, `chunk_idx`, `chunk_count`, `seq_or_frame`, `timestamp_us`) y peticion de keyframe ante perdida (cooldown 120 ms).
   - **Audio:** UDP PCM 48 kHz, 16-bit estereo, bloques de 5 ms (ring buffer 20 ms objetivo / 35 ms maximo).
   - **Mouse / Mando:** UDP estado/delta con failsafe al desconectar o expulsar (soltar teclas y neutralizar/desconectar mandos virtuales ViGEm).
5. **Telemetria obligatoria:** cada benchmark imprime metricas reales (`fps`, `mbps`, `rtt_ms`, `loss_pct`, `cap_enc_ms`, `dec_ms`, `ren_ms`, `drop`, `audio`, `gamepad`).
6. **Seguridad y secretos:** nunca incluir `.ini`, `.vikingo`, `.db`, `cloud_*_session.json`, `.keystore`, `.jks` ni secretos VPS en el repositorio ni en `dist/VikingoStream.zip`.

## Puertas de salida historicas (Etapas 1 a 6, completadas y protegidas contra regresion)

- **Etapa 1 (Enlace y telemetria):** Handshake + RTT < 2 ms (Ethernet) + `--mode load-test` UDP 30 Mbps por 10 s con < 0.5% perdida.
- **Etapa 2 (Video 1080p60):** Captura DXGI -> H.264 HW (`NATIVE_DXGI_MF`) -> UDP -> Decode HW (`HW_D3D11`) >= 58 FPS sostenidos, `enc_ms` < 10 ms, `dec_ms` < 10 ms.
- **Etapa 3 (Audio):** WASAPI Loopback -> PCM 48 kHz UDP -> WASAPI out.
- **Etapa 4 (Teclado y mouse):** `SendInput` + modo absoluto/relativo + atajo de liberacion (`Shift+F12`) + failsafe.
- **Etapa 5 (Mando Bluetooth):** Lectura DualShock 4/DualSense/XInput -> UDP -> ViGEmBus Xbox 360 en host.
- **Etapa 6 (Empaquetado):** Distribucion limpia en `dist/VikingoStream.zip` + `README.md` + `GUIA_USUARIO.md`.
