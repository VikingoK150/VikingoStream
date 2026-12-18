# VikingoStream — ROADMAP

Registro de mejoras planificadas posteriores a la v1.0 (`SPEC_LOCK.md` sigue gobernando el núcleo actual).

## v1.1 — Experiencia diaria en Windows

1. **Modo Inmersión (`Shift+F3`)**
   - Hook de teclado de bajo nivel (`WH_KEYBOARD_LL`) en el cliente cuando la ventana tiene foco.
   - Redirige `Alt+Tab`, tecla `Windows`, `Win+D`, `Win+Tab`, `Alt+F4` y `Ctrl+Esc` al host, manteniendo atajos de escape locales (`Shift+F3` y `Shift+F12`).

2. **Selector de monitor en el Host**
   - Elegir en el launcher o CLI qué salida transmitir (incluyendo pantallas virtuales como `Virtual Display Driver` para poder apagar el monitor físico de la PC).

3. **Vibración (Rumble) del mando**
   - Suscribirse a las notificaciones de vibración de `ViGEmBus` en el host y enviar `(motor_izq, motor_der)` por UDP hacia el cliente para activar los motores del DualShock 4 vía HID output.

4. **Portapapeles sincronizado de texto**
   - Mensajes de texto por el canal TCP existente al copiar/pegar entre laptop y PC anfitriona.

5. **Reconexión automática y política estricta de bitrate**
   - **Regla anti-pixelación:** el bitrate fijo manual será siempre el modo por defecto (para no repetir las caídas agresivas de calidad de Parsec).
   - Si se implementa ajuste adaptativo por pérdida UDP, será **opcional (desactivado por defecto)** y con **piso mínimo configurable** (por ejemplo, nunca bajar de 15-20 Mbps aunque caigan paquetes).
   - Reconexión automática ante microcortes de Wi-Fi sin cerrar la ventana.

6. **Micrófono remoto y mini HUD en pantalla completa**
   - Captura de micrófono en la laptop (`WASAPI Capture`) enviada por UDP PCM 48 kHz al dispositivo de entrada virtual elegido en el host (ej. `Virtual Mic for AudioRelay` o cable virtual).
   - Mini HUD opcional (`Shift+F4`) en una esquina para ver `FPS`, `RTT`, `Mbps` y `loss%` cuando se usa `F11`.

---

## v2.0 — Soporte multiplataforma (Android y Linux)

Ventaja de diseño actual: `crates/vikingo-proto` usa exclusivamente biblioteca estándar de Rust (`std`), sin ninguna dependencia de Windows, por lo que todo el protocolo TCP/UDP de video, audio, entrada y mando se reutiliza intacto.

- **Cliente Android:**
  - Compilar `vikingo-proto` (y el reensamblador/red) como librería nativa Rust (`cdylib` / JNI) dentro de una app Kotlin ligera.
  - Decodificación H.264 por hardware con `MediaCodec` directo a `SurfaceView` (cero copias), audio PCM 48 kHz 5 ms vía `AudioTrack` / Oboe, y mandos Bluetooth/USB por `InputDevice` + controles táctiles opcionales.
- **Linux (Cliente y Host):**
  - Cliente: decodificación hardware (`VA-API` / `Vulkan Video`), audio `PipeWire`, mandos con `gilrs`.
  - Host: captura `PipeWire` / KMS, codificación hardware (`VA-API` / `NVENC`), e emulación de mando nativa en el kernel vía `uinput` (sin drivers externos).

---

## Acceso fuera de LAN (sin servidores propios)

- Sin cuentas en la nube ni relays propios: usando **Tailscale** o **WireGuard** entre equipos, basta con introducir la IP del túnel en el cliente para conectar de extremo a extremo.
