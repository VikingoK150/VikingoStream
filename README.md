# VikingoStream





Streaming LAN de escritorio Windows a Windows: H.264 1080p60, audio PCM, teclado, mouse y mando remoto.





## Requisitos





- Host Windows 10/11 con GPU y encoder H.264 de hardware Media Foundation compatibles con DXGI Desktop Duplication. FFmpeg en PATH y AMD AMF sirven como respaldo. Instala ViGEmBus si necesitas el mando virtual Xbox 360.


- Cliente Windows 10/11 con GPU D3D11 y Media Foundation. Copia únicamente `vikingo-client.exe`; no requiere Rust, FFmpeg ni DLL adicionales.


- Ambos equipos deben tener acceso LAN directo al puerto TCP y UDP 38800.





## Compilación





Desde la raíz del workspace, en PowerShell:





```powershell


cargo fmt --all


cargo test


cargo build --release


```





Los ejecutables estarán en `target\release`.





## Arranque





En el host:





```powershell


.\target\release\vikingo-host.exe --bind 0.0.0.0:38800 --token vikingo-lan --encoder auto


```





En la laptop (ajusta la IP del host):





```powershell


.\vikingo-client.exe --host 192.168.0.150:38800 --token vikingo-lan --mode video --fps 60 --bitrate 40


```





| Opción | Alcance |


| --- | --- |


| `--bind IP:PUERTO` | Host: interfaz de escucha |


| `--encoder auto\|native\|ffmpeg` | Host: auto (predeterminado) intenta DXGI/MF y usa FFmpeg/AMF si falla la inicialización; native exige el encoder nativo; ffmpeg fuerza el respaldo |


| `--host IP:PUERTO` | Cliente: conexión directa |


| `--token TOKEN` | Ambos: mismo token LAN |


| `--fps 60`, `--bitrate 40` | Cliente: FPS y Mbps de video |


| `--no-vsync` | Cliente: VSync activado por defecto para fluidez sin tirones y sincronizacion con la pantalla; desactivalo para priorizar la latencia minima absoluta |


| `--no-audio` | Ambos: desactivar audio |


| `--audio-device "Nombre del dispositivo"` | Ambos: elegir endpoint de reproducción WASAPI |


| `--no-input` | Ambos: desactivar teclado y mouse |


| `--no-gamepad` | Ambos: desactivar mando |


| `--bench-secs 5` | Cliente: benchmark sin ventana durante cinco segundos de video, tras el arranque |


| `--mode load-test --mbps 30 --secs 10` | Cliente: prueba de enlace original |





## Controles





- F11 / Alt+Enter: alternar pantalla completa.


- Shift+F2: alternar mouse absoluto de escritorio y mouse relativo de juego (Raw Input).


- Shift+F1: mostrar u ocultar la ayuda rápida de atajos.
- Shift+F3: alternar el modo Inmersión.
- Shift+F4: mostrar u ocultar el HUD de rendimiento.
- Shift+F12: cerrar sesión. Esc se reenvía normalmente cuando la captura está activa. Los atajos Shift+F* solo se activan sin Ctrl ni Alt; AltGr+Q y los atajos Ctrl+Shift+F* se envían al host.


- Al perder el foco se libera el cursor y las teclas capturadas. Al desconectar, el host libera entradas y neutraliza el mando virtual.





## Red y permisos





Si Windows Firewall solicita permiso, habilita VikingoStream en la red privada y permite TCP/UDP 38800. Si se usa Windscribe, comprueba la opción Allow LAN Traffic. Para controlar aplicaciones elevadas puede ser necesario ejecutar el host como administrador. El escritorio seguro de UAC puede seguir bloqueando la inyección.





## Telemetría y verificación





La consola informa FPS, Mbps, RTT, dec_ms, ren_ms, tamaño de cola, descartes y pérdida UDP, estado del audio, buffer y underruns. El mando se detecta en caliente y se informa su conexión. El benchmark sin ventana no mide presentación; confirma recepción y decodificación.





Para comprobar audio sin realimentación, usa dos equipos o endpoints distintos. Comprueba visualmente la presentación, el sonido y el mando físico en la laptop antes de usarlo en juegos.




## Funciones v1.1

- `--monitor IDX` y `--list-monitors` en el host: seleccion de salida DXGI. El launcher muestra los monitores activos.
- `--immersion` en cliente: Shift+F3 alterna el reenvio de teclas del sistema solamente con foco. Shift+F4 alterna HUD. Shift+F12 permanece local.
- `--no-clipboard` en ambos ejecutables: desactiva la sincronizacion de texto; activada por defecto durante una sesion de video.
- `--adaptive-bitrate --min-bitrate 20` en el cliente: ajuste opcional. El bitrate fijo manual permanece predeterminado.
- Reconexion automatica en sesiones de video en vivo, conservando la ventana.
- `--mic --mic-device "Nombre"` en el cliente y `--mic-output-device "Nombre"` en el host: microfono remoto opcional. Sin salida elegida se descartan los paquetes.
- Rumble DS4: el host envia notificaciones de ViGEmBus y el cliente intenta la salida HID; la disponibilidad depende del dispositivo y su controlador.

## Novedades v1.2

- Launchers Win32 oscuros, con tarjetas, escala DPI, botones personalizados y selector de monitor.
- La forma del cursor del host se sincroniza con el cliente durante la sesión de video, excepto el modo relativo.
- Avisos temporales, ayuda flotante Shift+F1 y HUD rediseñado Shift+F4 con estados de VSync, Inmersión, Mouse Gamer y mando.
- El modo CLI, la codificación nativa y las funciones de la v1.1 siguen disponibles.
## Conexión remota mediante VPS (E2E)

El modo LAN directo por IP sigue disponible. Para usar el encuentro VPS, rellena **Servidor VPS**, **ID del Host** y **Secreto VPS** en ambos launchers. Usa también el mismo token de sesión fuerte y distinto del secreto VPS.

- Host: `--vps 203.0.113.10:38810 --host-id pc --vps-secret SECRETO`
- Cliente: `--vps 203.0.113.10:38810 --host-id pc --vps-secret SECRETO --transport auto`
- `--transport lan|p2p|relay` permite forzar una ruta E2E para diagnóstico.
- Auto intenta LAN, luego P2P directo y finalmente relay UDP. El título, el aviso de conexión y la telemetría identifican la ruta activa.
- El protocolo de sesión usa X25519 efímero, HKDF-SHA256 y ChaCha20-Poly1305. El secreto VPS se entrega al servidor para registro; el token de sesión se utiliza para autenticar las claves de los extremos.
- El relay reenvía datagramas cifrados sobre UDP 38810. Los canales internos del host/cliente conservan los pipelines nativos.
- La conexión directa clásica mantiene su protocolo TCP/UDP original. Para cifrado usa el modo VPS, incluso cuando selecciona LAN.

El servidor multiplataforma se compila con `cargo build --release -p vikingo-rendezvous`. Consulta [deploy/VPS_DEPLOY.md](deploy/VPS_DEPLOY.md) para instalarlo en Ubuntu 24.04. No publiques los archivos INI con los secretos.

## VikingoStream v2.1 — Launchers y perfiles

Los launchers usan WebView2 nativo de Windows (Runtime del sistema) mediante Rust
y activos HTML/CSS/JS embebidos. No requieren Node, conexión web ni DLLs
distribuidas junto a los ejecutables. Si falta el Runtime, el launcher indica
cómo instalar Microsoft Edge WebView2 y abre el launcher clásico.

- Host: configura el VPS y el ID, inicia el host y comparte un archivo
  `.vikingo`, un enlace `vikingo://v1/…` o un código QR sin servicios externos.
- Cliente: importa el archivo o pega el enlace, selecciona una PC y conecta.
  Los perfiles se guardan localmente en `vikingo-profiles.ini`.
- La configuración avanzada conserva encoder, monitor y opciones de entrada,
  audio, micrófono, VSync y bitrate.
- El puerto VPS por defecto es 38810. Por ejemplo, `--vps 127.0.0.1` es válido.
- Los perfiles y enlaces contienen el token E2E y el secreto VPS. Compártelos en privado.
`--force-relay` es un alias de `--transport relay` para las pruebas E2E.

## v2.2 — VikingoCloud

Cuenta opcional, hosts sincronizados y códigos cortos de acceso con aprobación
en vivo. El modo LAN y los perfiles offline siguen disponibles.
El secreto de sesión cloud se guarda en LOCALAPPDATA protegido por Windows DPAPI.
El servicio vikingo-cloud usa SQLite, Argon2id y tokens de sesión con TTL de 30 días.
Para pruebas locales, cambia el servidor cloud a http://127.0.0.1:38820.
En producción usa HTTPS y sigue deploy/VPS_DEPLOY.md. Los códigos no entregan
credenciales hasta que el dueño del Host aprueba la solicitud.
