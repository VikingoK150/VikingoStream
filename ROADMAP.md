# VikingoStream - ROADMAP

Registro de hitos completados y mejoras planificadas (`SPEC_LOCK.md` sigue gobernando los invariantes del motor de streaming).

## Completado (v1.0 a v2.2.1)

- **v1.0 - v1.2 (Motor LAN de baja latencia):**
  - Encoder nativo `NATIVE_DXGI_MF` (DXGI + shader HLSL BGRA a NV12 BT.709 Studio + Media Foundation H.264 CBR, pool de 6 texturas, GOP 300, fallback FFmpeg AMF sin sleep).
  - Cliente `HW_D3D11` (shader HLSL NV12 BT.709, swapchain de 2 buffers, VSync por defecto, `SetMaximumFrameLatency(1)`).
  - Audio WASAPI PCM 48 kHz estereo en bloques de 5 ms y microfono remoto opcional.
  - Teclado/mouse (`SendInput` + Raw Input gamer), sincronizacion de 14 cursores, portapapeles de texto, Modo Inmersion (`Shift+F3`), HUD (`Shift+F4`), ayuda (`Shift+F1`), desconexion (`Shift+F12`) y pantalla completa (`F11`) sin chocar con `AltGr+Q` (`@`).
  - Mandos DualShock 4 (USB/BT trama corta `0x01` y larga `0x11`) y DualSense por HID nativo + `gilrs` hacia ViGEmBus Xbox 360 con vibracion (Rumble).
  - Ejecutables Windows portables (`+crt-static`, sin consola negra, 0 DLLs externas).
- **v2.0 (Conexion remota E2E sin VPN ni abrir puertos):**
  - Cifrado extremo a extremo X25519 + HKDF-SHA256 + ChaCha20-Poly1305 con ventana anti-replay de 64 paquetes.
  - Canal de control fiable sobre un unico puerto UDP (`MAX_UDP_PAYLOAD = 1140`).
  - Servidor `vikingo-rendezvous` en VPS (`217.216.66.240:38810/udp`) con cascada automatica `LAN -> P2P -> RELAY` (relay ciego `VKR1`).
- **v2.1 (UI WebView2 y perfiles offline):**
  - Interfaz oscura nordico/gaming embebida con WebView2 loader estatico.
  - Perfiles portables `.vikingo`, enlaces `vikingo://v1/...` y codigo QR SVG 100% offline.
  - Normalizacion automatica de direcciones VPS (`:38810` por defecto) y maquina de estados VPS con badge ambar y limpieza automatica de banner.
- **v2.2 / v2.2.1 (VikingoCloud y cero configuracion manual):**
  - Backend `vikingo-cloud` (Axum + SQLite bundled + Argon2id + sesiones de 30 dias + rate limiting) desplegado en `https://stream.vikingonet.com` detras de Caddy HTTPS.
  - Sincronizacion automatica de hosts propios en la nube, tokens locales cifrados con Windows DPAPI y codigos cortos hibridos (temporales de 15 min y permanentes tipo `A542`) con modal de aprobacion en vivo en el Host.
  - Autoconfiguracion de VPS por defecto al iniciar sesion, estado desconectado inmediato al detener Host, limpieza automatica al cambiar `host_id`, eliminacion de PCs desde las tarjetas de la nube y errores WinHTTP/CLI en espanol legible.

---

## Proximas fases planificadas

### v2.3 - App unica (`VikingoStream.exe`) con selector diagonal
- Unificar `VikingoStream-Host.exe` y `VikingoStream-Client.exe` en un solo ejecutable portable `VikingoStream.exe`.
- Pantalla inicial dividida en diagonal con dos opciones claras: **Host (Transmitir este PC)** y **Cliente (Conectar a un PC)**.
- Switch/pestana `Host | Cliente` en la barra superior para cambiar de vista en cualquier momento, bloqueado mientras exista una transmision o sesion activa.
- Sesion de cuenta VikingoCloud compartida entre ambas vistas.
- Preservar flags CLI (`--role host` / `--role client`) para compatibilidad con benchmarks y `--mode load-test`.

### v2.4 - Multi-cliente cooperativo en el Host
- Un solo encoder GPU compartido en el Host con fan-out UDP cifrado hacia multiples clientes simultaneos.
- Hasta 4 mandos Xbox 360 virtuales en ViGEmBus (uno por jugador conectado).
- Panel de permisos por cliente en vivo: `Solo ver`, `Mando`, `Teclado y Mouse` y `Expulsar`.

### v2.5 - Pulido de producto en Windows
1. **Bandeja del sistema (System Tray) + "Iniciar con Windows" en el Host:** mantener el PC disponible en segundo plano sin dejar una ventana abierta en la barra de tareas.
2. **Auto-actualizador desde GitHub Releases:** comprobar la ultima version al iniciar y ofrecer un boton directo de actualizacion sin buscar el ZIP manualmente.
3. **Perfiles rapidos de calidad, 720p/1080p, 30/60/120 FPS y HEVC (H.265) opcional:** presets como `LAN Ultra`, `Wi-Fi Remoto` y `Datos Moviles 4G`; H.265 opcional para reducir casi a la mitad el ancho de banda en redes remotas manteniendo nitidez. Se conserva el bitrate manual fijo por defecto.
4. **Asociacion de archivos `.vikingo` y protocolo `vikingo://` en Windows:** instalador ligero opcional para abrir enlaces o perfiles recibidos con doble clic.
5. **Reconexion silenciosa e indicador de calidad de red en tiempo real:** icono de senal (verde/amarillo/rojo) y recuperacion automatica ante microcortes o cambio de red (por ejemplo Wi-Fi a datos moviles).

### v2.6 - Cliente nativo Android (`VikingoStream-Android.apk`)
- Compilado directamente con JDK (`Z:\Android Studio\jbr`) y Android SDK `36.0.0`.
- Compatible con Android TV y telefonos/tablets.
- Decodificacion H.264/HEVC por hardware via `MediaCodec` directo a `SurfaceView`, audio PCM via `AudioTrack`, mandos Bluetooth/USB (`InputDevice`) y navegacion D-pad en TV.
- Inicio de sesion en `https://stream.vikingonet.com`, codigos cortos con aprobacion en el Host e importacion por escaner QR.

### v3.0 - Soporte nativo Linux (Cliente y Host)
- **Cliente:** decodificacion hardware (`VA-API` / `Vulkan Video`), audio `PipeWire`, mandos con `gilrs`.
- **Host:** captura `PipeWire` / KMS, codificacion hardware (`VA-API` / `NVENC`) y emulacion de mando nativa via `uinput`.
