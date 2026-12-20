# VikingoStream - ROADMAP

Registro de hitos completados y mejoras planificadas (`SPEC_LOCK.md` sigue gobernando los invariantes del motor de streaming).

## Completado (v1.0 a v2.8.0)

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

- **v2.6 (Cliente nativo Android y Android TV - `VikingoStream-Android.apk`):**
  - Compilado directamente con JDK (`--release 17`) y Android SDK `36.0.0` (Java 17 puro, sin Gradle, NDK ni JARs externos).
  - Compatible con telefonos, tablets y Android TV en un solo APK (`LAUNCHER` + `LEANBACK_LAUNCHER`).
  - Cifrado E2E y protocolo exactos de `vikingo-proto` (X25519, HKDF-SHA256, ChaCha20-Poly1305, cascada `LAN -> P2P -> RELAY`).
  - Interfaz Apple Grafito Oscuro, decodificacion H.264/HEVC por hardware (`MediaCodec` directo a `SurfaceView`), audio PCM via `AudioTrack`, mandos Bluetooth/USB (`InputDevice`) y navegacion D-pad.
  - Proporcion exacta 16:9 (con opcion Llenar pantalla), modo tactil directo / modo raton (trackpad con cursor visual 1:1) e inicio de sesion en `https://stream.vikingonet.com`, codigos cortos y enlaces `vikingo://`.
- **v2.7 - v2.7.3 (Host Android, barra lateral, teclado completo y orientacion):**
  - Host Android integrado en el mismo APK (`MediaProjection` + `MediaCodec` H.264 de baja latencia + `AccessibilityService` con coordenadas fisicas completas), tarjeta clara de activacion de Accesibilidad (flujo de 2 pasos para Android 13+) y aviso de modo solo ver en Windows.
  - Barra lateral flotante de 9 botones en Windows (`Vol+`, `Vol-`, `Notif`, `Atras`, `Inicio`, `Apps`, `Pegar`, `Rotar`, `Bloquear`, ocultable con `Shift+F5`), con volumen directo incluso sin Accesibilidad.
  - Teclado espanol completo via `WM_CHAR` Unicode (`ControlMsg::TextInput`), `Enter` via `ACTION_IME_ENTER`, `Suprimir`, flechas/`Inicio`/`Fin` con `Shift`, `Ctrl+A/C/V/X` con `ClipboardManager` real, gestos continuos (`continueStroke`), tap de 15 ms y zoom multitactil con `Ctrl+Rueda`.
  - Audio interno del telefono hacia la PC via `AudioPlaybackCapture` (Android 10+, PCM 48 kHz estereo en bloques de 960 bytes), `SCREEN_DIM_WAKE_LOCK` opcional, registro de todas las IPs LAN Wi-Fi (`localLanAddrs`) y ajustes de Host (`2-12 Mbps`, `30/60 FPS`, `960p/1280p`).
  - Rotacion en vivo del telefono Host desde la PC (`TYPE_ACCESSIBILITY_OVERLAY`, restaurada al detener Host) y selector de orientacion (`Horizontal / Automatico / Vertical`) en `StreamActivity` del cliente Android.
  - Tarjetas de equipos unificadas con etiqueta `"Mi cuenta"` / `"Mi cuenta · LAN"` y subtitulo `"Android"`.

---

## VikingoStream v2.8.0

- Cambio de monitor durante la sesión: Shift+F6 en Windows, menú de sesión en Android y botón del Host Windows. Requiere dos salidas DXGI activas y permiso de teclado/ratón.
- Modo privacidad del Host Windows: activación en vivo desde la tarjeta Host o con `--privacy-mode`. Requiere exclusión de captura de Windows 10 2004 o superior. Ctrl+Alt+Shift+P desactiva la ventana local de emergencia.
- Fuente de audio: sistema completo por defecto; opción de aplicación visible mediante WASAPI Process Loopback (`--audio-pid PID`, compilación Windows 20348 o superior). Si falla la activación, se usa el sistema completo.
- Las salidas DXGI asociadas a controladores virtuales conocidos aparecen con la etiqueta (Virtual). Se requiere que el controlador y la salida ya estén disponibles en Windows.

## Proximas fases planificadas

### v2.9 - Entrada y clientes adicionales
- Multitáctil real con InjectTouchInput.
- Cliente Web con WebCodecs.
- HEVC 4:4:4 opcional en GPU compatible.

### v3.0 - Soporte nativo Linux (Cliente y Host)
- **Cliente:** decodificacion hardware (`VA-API` / `Vulkan Video`), audio `PipeWire`, mandos con `gilrs`.
- **Host:** captura `PipeWire` / KMS, codificacion hardware (`VA-API` / `NVENC`) y emulacion de mando nativa via `uinput`.
