# VikingoStream - ROADMAP

Registro de hitos completados y mejoras planificadas (`SPEC_LOCK.md` sigue gobernando los invariantes del motor de streaming).

## Completado (v1.0 a v2.5.0)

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
  - Interfaz oscura embebida con WebView2 loader estatico.
  - Perfiles portables `.vikingo`, enlaces `vikingo://v1/...` y codigo QR SVG 100% offline.
  - Normalizacion automatica de direcciones VPS (`:38810` por defecto) y maquina de estados VPS con badge ambar y limpieza automatica de banner.
- **v2.2 / v2.2.1 (VikingoCloud y cero configuracion manual):**
  - Backend `vikingo-cloud` (Axum + SQLite bundled + Argon2id + sesiones de 30 dias + rate limiting) desplegado en `https://stream.vikingonet.com` detras de Caddy HTTPS.
  - Sincronizacion automatica de hosts propios en la nube, tokens locales cifrados con Windows DPAPI y codigos cortos hibridos (temporales de 15 min y permanentes tipo `A542`) con modal de aprobacion en vivo en el Host.
  - Autoconfiguracion de VPS por defecto al iniciar sesion, estado desconectado inmediato al detener Host, limpieza automatica al cambiar `host_id` y errores WinHTTP/CLI en espanol legible.
- **v2.3 (App unica `VikingoStream.exe` con selector diagonal):**
  - Host y Cliente unificados en un unico ejecutable portable `VikingoStream.exe` (`+crt-static`, 0 DLLs externas, 0 consola negra).
  - Pantalla inicial dividida en diagonal (`Host | Cliente`) y switch superior bloqueado durante sesion activa.
  - Sesion VikingoCloud unificada con migracion DPAPI automatica desde v2.2.
- **v2.4 (Multi-cliente cooperativo en el Host):**
  - Hasta 4 clientes simultaneos compartiendo 1 solo encoder GPU y 1 captura de audio WASAPI (fan-out UDP y sesiones remotas E2E concurrentes).
  - Hasta 4 mandos Xbox 360 virtuales en ViGEmBus con enrutamiento individual de entrada y vibracion.
  - Panel de jugadores conectados en vivo con permisos (`Solo ver`, `Mando`, `Teclado+Mouse`, `Completo`) y expulsion individual (`KICK`).
- **v2.5.0 (Pulido de producto Windows y rediseno Apple Grafito Oscuro):**
  - Bandeja del sistema (System Tray) e "Iniciar con Windows" sin permisos de administrador.
  - Auto-actualizador desde GitHub Releases.
  - Presets rapidos de calidad (`LAN Ultra`, `Wi-Fi Remoto`, `Datos 4G`), resoluciones 720p/1080p, 30/60/120 FPS y codec HEVC (H.265) opcional con fallback automatico a H.264.
  - Asociacion de archivos `.vikingo` y protocolo `vikingo://` por usuario en Windows.
  - Reconexion silenciosa e indicador de calidad de red en tiempo real en el HUD.
  - Rediseno completo en estilo Apple Grafito Oscuro (`#0E1015` + `#2F81F7`): header translucido fijo, chip de cuenta compacto, vista Host limpia con modal `Compartir acceso`, cuadricula unificada `Tus equipos` (`Todos / Nube / Local`), ajustes por 4 pestanas, skeletons de carga y toasts flotantes.
  - Correccion definitiva de eliminacion de PCs en la nube (refresco cada 15 s sin destruir DOM y sin re-publicacion fantasma al cambiar a la pestana Host).

---

## Proximas fases planificadas

### v2.6 - Cliente nativo Android (`VikingoStream-Android.apk`)
- Compilado directamente con JDK (`Z:\Android Studio\jbr`, `--release 17`) y Android SDK `36.0.0` (sin Gradle/AGP).
- Compatible con Android TV y telefonos/tablets en un solo APK (`LAUNCHER` + `LEANBACK_LAUNCHER`).
- Cifrado E2E y protocolo exactos de `vikingo-proto` en Java 17 puro (X25519, HKDF-SHA256, ChaCha20-Poly1305, cascada `LAN -> P2P -> RELAY`).
- Decodificacion H.264/HEVC por hardware via `MediaCodec` directo a `SurfaceView`, audio PCM via `AudioTrack`, mandos Bluetooth/USB (`InputDevice`), controles tactiles y navegacion D-pad en TV.
- Inicio de sesion en `https://stream.vikingonet.com`, codigos cortos con aprobacion en el Host e importacion de enlaces `vikingo://`.

### v3.0 - Soporte nativo Linux (Cliente y Host)
- **Cliente:** decodificacion hardware (`VA-API` / `Vulkan Video`), audio `PipeWire`, mandos con `gilrs`.
- **Host:** captura `PipeWire` / KMS, codificacion hardware (`VA-API` / `NVENC`) y emulacion de mando nativa via `uinput`.
