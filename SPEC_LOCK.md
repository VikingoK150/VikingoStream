# VikingoStream — SPEC_LOCK (Contrato Técnico)

**Estado:** Activo  
**Stack único:** Rust (workspace Cargo: `vikingo-proto`, `vikingo-host`, `vikingo-client`).  
**Objetivo:** Streaming interactivo local 1080p @ 60 FPS entre PC anfitriona (`192.168.0.150`, RX 6700 XT, ViGEmBus) y laptop cliente (i5-8250U, UHD 620, DualShock 4 v2 Bluetooth).

## Reglas duras (anti-deriva)
1. **Un solo lenguaje:** Todo en Rust. Prohibido mezclar Python, Node, Electron o servidores web.
2. **Binarios portables:** Compilar siempre en `--release` para obtener `vikingo-host.exe` y `vikingo-client.exe` sin dependencias externas en la laptop.
3. **Alcance cerrado (fuera de alcance hoy):**
   - Sin descubrimiento mDNS/broadcast (conexión directa por IP).
   - Sin WebRTC, STUN, TURN, relays ni cuentas en la nube.
   - Sin soporte Linux/macOS, HDR, rumble/vibración o multi-cliente.
4. **Transporte por tipo de flujo (Puerto base UDP/TCP `38800`):**
   - **Control / Teclado:** TCP (`TCP_NODELAY`), handshake autenticado con token LAN.
   - **Video:** UDP en chunks <= 1200 bytes con header propio (`frame_id`, `chunk_idx`, `chunk_count`, `flags`, `t_capture_us`) y petición de keyframe ante pérdida.
   - **Audio:** UDP PCM 48 kHz, 16-bit estéreo, bloques de 10 ms (0 ms latencia de códec).
   - **Mouse / Mando:** UDP estado/delta a 125-250 Hz, con failsafe al desconectar (soltar teclas y centrar/desconectar ViGEm).
5. **Telemetría obligatoria:** Cada etapa imprime métricas reales por segundo (`fps`, `mbps`, `rtt_ms`, `loss_pct`, `cap_ms`, `enc_ms`, `dec_ms`).

## Puertas de salida por etapa
- **Etapa 1 (Enlace y telemetría):** Handshake + RTT < 2 ms (Ethernet) + prueba de carga UDP 30 Mbps por 10 s con < 0.5% pérdida.
- **Etapa 2 (Video 1080p60):** Captura DXGI (RX 6700 XT) -> H.264 HW -> UDP -> Decode HW (UHD 620) >= 58 FPS sostenidos, `enc_ms` < 10 ms, `dec_ms` < 10 ms.
- **Etapa 3 (Audio):** WASAPI Loopback -> PCM 48kHz 10ms UDP -> WASAPI out (buffer <= 30 ms, 2 min sin cortes).
- **Etapa 4 (Teclado y mouse):** `SendInput` + modo absoluto/relativo + atajo de liberación + failsafe.
- **Etapa 5 (Mando Bluetooth):** Lectura DualShock 4 en laptop -> UDP -> ViGEmBus Xbox 360 en host.
- **Etapa 6 (Empaquetado):** `config.toml` + `README.md` de arranque y firewall.
