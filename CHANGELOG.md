# Historial de cambios

Formato inspirado en [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/). Los hitos se reconstruyen de ROADMAP y el historial Git. Cuando varias versiones estan agrupadas en las fuentes, el detalle individual queda sin atribuir.

## [Sin publicar]
### Añadido
- Manual de seguridad, protocolo de benchmarking y cronometro visual.
- Plantillas comunitarias y automatizacion de compilaciones.

## [2.8.0]

- Cambio de monitor durante la sesión: Shift+F6 en Windows, menú de sesión en Android y botón del Host Windows. Requiere dos salidas DXGI activas y permiso de teclado/ratón.
- Modo privacidad del Host Windows: activación en vivo desde la tarjeta Host o con `--privacy-mode`. Requiere exclusión de captura de Windows 10 2004 o superior. Ctrl+Alt+Shift+P desactiva la ventana local de emergencia.
- Fuente de audio: sistema completo por defecto; opción de aplicación visible mediante WASAPI Process Loopback (`--audio-pid PID`, compilación Windows 20348 o superior). Si falla la activación, se usa el sistema completo.
- Las salidas DXGI asociadas a controladores virtuales conocidos aparecen con la etiqueta (Virtual). Se requiere que el controlador y la salida ya estén disponibles en Windows.

## [2.7.3]
### Añadido
- Host Android, orientacion en vivo y control desde Windows con teclado español, barra lateral, volumen, gestos y portapapeles (serie 2.7).
## [2.7.2]
### Cambiado
- Iteracion de la serie 2.7; sin registro separado suficiente.
## [2.7.1]
### Cambiado
- Iteracion de la serie 2.7; sin registro separado suficiente.
## [2.7.0]
### Añadido
- Host Android con MediaProjection, MediaCodec y AccessibilityService.
## [2.6.0]
### Añadido
- Cliente Android/Android TV nativo Java 17, MediaCodec, audio, mandos y modo tactil/raton.
## [2.5.0]
### Añadido
- Tray, actualizador, presets, HEVC con fallback, reconexion, asociaciones y UI Grafito Oscuro.
## [2.4.0]
### Añadido
- Hasta cuatro clientes, captura compartida, permisos y expulsion.
## [2.3.0]
### Añadido
- Aplicacion Windows unificada y migracion de sesion DPAPI.
## [2.2.1]
### Corregido
- Autoconfiguracion VPS, estado offline, duplicados y mensajes de error.
## [2.2.0]
### Añadido
- Cuenta VikingoCloud, sincronizacion y codigos aprobados por Host.
## [2.1.0]
### Añadido
- UI WebView2, perfiles offline, enlaces y QR.
## [2.0.0]
### Añadido
- E2E, rendezvous y cascada LAN/P2P/RELAY.
## [1.2.0]
### Añadido
- Motor LAN Windows, H.264 hardware, audio, controles y empaquetado (serie 1.x).
## [1.1.0]
### Cambiado
- Iteracion del motor LAN, sin historial granular disponible.
## [1.0.0]
### Añadido
- Motor LAN inicial Windows; detalles agrupados en ROADMAP.

## Limitaciones conocidas actuales

- Sin cliente/host Linux, macOS o iOS; los servidores independientes si funcionan en Linux.
- Sin firma Authenticode comercial de la app Windows y sin auditoria criptografica externa.
- Android 15 QPR1+ puede revocar MediaProjection al bloquear manualmente.
- LAN directa clasica sin VPS transmite en texto plano.
- Resultados glass-to-glass pendientes de medicion fisica.
