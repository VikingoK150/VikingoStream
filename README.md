# VikingoStream

## VikingoStream v2.8.0

- Cambio de monitor durante la sesión: Shift+F6 en Windows, menú de sesión en Android y botón del Host Windows. Requiere dos salidas DXGI activas y permiso de teclado/ratón.
- Modo privacidad del Host Windows: activación en vivo desde la tarjeta Host o con `--privacy-mode`. Requiere exclusión de captura de Windows 10 2004 o superior. Ctrl+Alt+Shift+P desactiva la ventana local de emergencia.
- Fuente de audio: sistema completo por defecto; opción de aplicación visible mediante WASAPI Process Loopback (`--audio-pid PID`, compilación Windows 20348 o superior). Si falla la activación, se usa el sistema completo.
- Las salidas DXGI asociadas a controladores virtuales conocidos aparecen con la etiqueta (Virtual). Se requiere que el controlador y la salida ya estén disponibles en Windows.

Próximas versiones: v2.9 (multitáctil real, cliente Web/WebCodecs y HEVC 4:4:4 opcional); v3.0 (Host y Cliente Linux nativos).


[Benchmarks](BENCHMARKS.md) | [Seguridad](SECURITY.md) | [Historial](CHANGELOG.md) | [Hoja de ruta](ROADMAP.md) | [Cronometro](docs/stopwatch.html) | [Discussions](https://github.com/VikingoK150/VikingoStream/discussions)

VikingoStream es una aplicacion de streaming de pantalla y control remoto de baja latencia, con cifrado extremo a extremo en sesiones VPS/E2E, para **Windows 10/11**, **Android** y **Android TV**.

Te permite resolver tres casos de uso con dos unicos archivos (`VikingoStream.exe` y `VikingoStream-Android.apk`):

- **PC a PC:** juega o trabaja en tu PC principal desde otra PC o laptop, en casa o por Internet.
- **Android / Android TV a PC:** usa tu celular, tablet o televisor Android para ver y controlar tu PC (con tactil, cursor tipo raton o mando Bluetooth/USB).
- **PC a Android:** mira y controla la pantalla de tu telefono Android desde tu PC, con teclado espanol completo, audio interno del telefono, barra lateral de botones y rotacion en vivo.

No necesitas abrir puertos en el router, no necesitas instalar VPNs externas como Tailscale o WireGuard y los ejecutables son 100% portables.

**Versión local v2.8.0. Versiones publicadas:** [GitHub Releases](https://github.com/VikingoK150/VikingoStream/releases/latest)

---

## Indice

1. [Que descargar (que archivo va en cada dispositivo)](#1-que-descargar-que-archivo-va-en-cada-dispositivo)
2. [Conceptos basicos en 30 segundos](#2-conceptos-basicos-en-30-segundos)
3. [Transmitir desde tu PC Windows (Host)](#3-transmitir-desde-tu-pc-windows-host)
4. [Conectarte desde otra PC o laptop Windows (Cliente)](#4-conectarte-desde-otra-pc-o-laptop-windows-cliente)
5. [Usar Android o Android TV para controlar tu PC (Cliente Android)](#5-usar-android-o-android-tv-para-controlar-tu-pc-cliente-android)
6. [Ver y controlar tu telefono Android desde tu PC (Host Android)](#6-ver-y-controlar-tu-telefono-android-desde-tu-pc-host-android)
7. [Solucion de problemas frecuentes (FAQ)](#7-solucion-de-problemas-frecuentes-faq)
8. [Seguridad y privacidad](#8-seguridad-y-privacidad)
9. [Referencia tecnica, compilacion y auto-hospedaje](#9-referencia-tecnica-compilacion-y-auto-hospedaje)

---

## 1. Que descargar (que archivo va en cada dispositivo)

Si eres usuario final, **no necesitas bajar nada complicado ni instalar dependencias**. En la seccion de Assets del Release encontraras tres archivos:

| Archivo | Donde se usa | Necesario? | Que contiene |
|---|---|---|---|
| `VikingoStream.exe` | Windows 10/11 (x64) | Si (en PC) | App unica portable con **Host** y **Cliente** incluidos. No requiere DLLs externas ni instalador. |
| `VikingoStream-Android.apk` | Android 9+, tablets y Android TV | Si (en Android) | App unica con **Host** y **Cliente** incluidos. |
| `VikingoStream.zip` | Opcional (todo en un paquete) | Opcional | Todo organizado en carpetas (`PC/`, `Android/` y `Servidor-Propio/`), incluyendo el instalador de mando virtual `ViGEmBus_Setup.exe`. |

### Verificar integridad

Descarga SHA256SUMS.txt del Release y compara con Get-FileHash -Algorithm SHA256 o sha256sum -c SHA256SUMS.txt. Consulta [SECURITY.md](SECURITY.md).

### Que trae `VikingoStream.zip` por dentro

| Ruta en el ZIP | Para que sirve | Necesitas abrirlo? |
|---|---|---|
| `PC/VikingoStream.exe` | App principal de Windows (Host y Cliente). | Si. |
| `PC/ViGEmBus_Setup.exe` | Driver oficial de mando virtual Xbox 360 (ViGEmBus v1.22.0, firmado por Nefarius). | Solo en la PC que transmite (**Host**), una sola vez, si vas a usar mandos. |
| `PC/LEEME.txt` | Resumen rapido en texto plano. | Opcional. |
| `Android/VikingoStream-Android.apk` | App nativa de Android y Android TV (Host y Cliente). | Si, pasala e instalala en tu telefono/tablet/TV. |
| `Servidor-Propio/vikingo-cloud.exe` | Backend opcional de cuentas y codigos cortos para montar tu propio servidor. | No. La app ya usa `https://stream.vikingonet.com`. |
| `Servidor-Propio/vikingo-rendezvous.exe` | Servidor opcional de enlace P2P/relay cifrado para montar tu propio VPS. | No. |

### Aviso de Windows SmartScreen y requisitos

- En Windows 10/11, como `VikingoStream.exe` no tiene certificado comercial de pago, la primera vez puede aparecer la pantalla azul de SmartScreen ("Windows protegio su PC"). Si lo descargaste desde este repositorio oficial, pulsa **Mas informacion -> Ejecutar de todas formas**.
- `ViGEmBus_Setup.exe` si conserva su firma oficial de Nefarius Software Solutions e.U.
- La interfaz de Windows usa **Microsoft Edge WebView2 Runtime**, que ya viene integrado en Windows 11 (y en casi todos los Windows 10 actualizados). Si tu equipo no lo tiene, la propia app te indicara como instalarlo.
- `VikingoStream.exe` no incluye ni necesita Rust, Python, Node ni FFmpeg para conectarse.

---

## 2. Conceptos basicos en 30 segundos

### Host vs Cliente

Tanto en Windows como en Android, **la misma app cumple los dos roles**:

- **Host (quien transmite):** es el equipo cuya pantalla se comparte y se controla (por ejemplo, tu PC gamer o tu telefono Android).
- **Cliente (quien se conecta):** es el equipo desde el que miras y controlas la pantalla (por ejemplo, tu laptop, tu Android TV o tu PC viendo tu telefono).

Puedes cambiar entre **Host** y **Cliente** en cualquier momento desde la barra superior (mientras no haya una transmision activa).

### Tres formas de conectarte

1. **Cuenta VikingoCloud (recomendada, la mas facil):** creas una cuenta con correo y clave en `https://stream.vikingonet.com` dentro de la app. Inicias sesion en ambos equipos y tus dispositivos aparecen solos en **Tus equipos** con un clic en **Conectar**.
2. **Codigo corto (para invitar a alguien sin tu cuenta):** el Host genera un codigo temporal (15 minutos, un solo uso) o un codigo permanente (tipo `A542`). El invitado pulsa **Unirse con codigo**, escribe el codigo y su nombre, y el Host pulsa **Permitir** en vivo.
3. **Modo 100% offline / LAN (sin cuenta y sin Internet):** usas un archivo `.vikingo`, un enlace privado `vikingo://`, un codigo QR offline o la IP local directa (por ejemplo `192.168.0.150`).

### Como viaja la conexion (LAN, P2P o RELAY)

Cuando te conectas mediante cuenta, codigo corto o perfil VPS, VikingoStream prueba automaticamente en este orden priorizando rutas directas:

1. **`LAN` (directo en tu Wi-Fi o cable):** si ambos equipos estan en la misma red local, el trafico va directo entre ellos.
2. **`P2P` (directo por Internet):** si estan en redes distintas, intenta perforar NAT (hole punching) para conectar ambos equipos sin pasar por servidores intermedios.
3. **`RELAY` (respaldo cifrado):** si la red es muy restrictiva (por ejemplo CGNAT estricto de 4G/5G), el servidor VPS reenvia paquetes ya cifrados sin poder leerlos.

> **Importante:** en las tarjetas de **Tus equipos**, la etiqueta **`Mi cuenta`** solo indica que ese equipo vino sincronizado desde tu cuenta VikingoCloud (no significa que el video este pasando por Internet). Para saber la ruta real en vivo durante la sesion en PC, pulsa **`Shift+F4`** y mira el indicador **`[LAN]`**, **`[P2P]`** o **`[RELAY]`**.

---

## 3. Transmitir desde tu PC Windows (Host)

Sigue estos pasos en el PC principal que quieres controlar desde otros equipos:

### Paso 1: Ubica `VikingoStream.exe`
- Si bajaste el `.exe` suelto, guardalo en una carpeta fija, por ejemplo `C:\VikingoStream\VikingoStream.exe`.
- Si bajaste `VikingoStream.zip`, descomprimelo en una carpeta fija. **No lo ejecutes desde dentro del ZIP.**

### Paso 2: Instala el mando virtual (solo si usaras mandos)
- Si planeas jugar desde laptop o Android usando mando, abre `PC/ViGEmBus_Setup.exe` (incluido en `VikingoStream.zip`) y completa la instalacion una sola vez.
- Si solo vas a usar teclado y mouse, puedes saltarte este paso.

### Paso 3: Abre VikingoStream en modo Host
1. Haz doble clic en `VikingoStream.exe`.
2. En la pantalla inicial dividida en diagonal, haz clic en **Transmitir este PC (Host)**.

### Paso 4: Inicia sesion (recomendado)
1. Pulsa **Iniciar sesion** arriba a la derecha.
2. Elige crear cuenta, introduce tu correo y una clave de al menos 8 caracteres.
3. La app guarda tu sesion cifrada localmente con Windows DPAPI y **autoconfigura el servidor remoto por ti**. No tienes que escribir IPs, puertos ni claves tecnicas.

### Paso 5: Pulsa Iniciar transmision
- Haz clic en **Iniciar transmision**.
- Si el Firewall de Windows pregunta, marca **Redes privadas** y pulsa **Permitir acceso** (puerto TCP/UDP `38800`).
- Veras el estado en verde: `En linea · VPS` (con cuenta) o `En linea · LAN` (sin cuenta).

### Paso 6: Compartir acceso (opcional, para invitados o sin cuenta)
En la tarjeta principal del Host, pulsa **Compartir acceso**:
- **Codigo rapido (15 min):** genera un codigo de un solo uso ideal para soporte o visitas rapidas.
- **Codigo permanente:** genera un codigo corto fijo que puedes copiar, regenerar o revocar cuando quieras.
- **Codigo QR y enlace:** muestra un QR offline para escanear o un enlace privado `vikingo://v1/...` para copiar.
- **Exportar `.vikingo`:** guarda un archivo con todos los ajustes de conexion para abrirlo en otro equipo.

Por seguridad, cuando alguien use un codigo corto aparecera un aviso en el Host con su nombre y dos botones: **Rechazar** y **Permitir**. Nadie entra sin tu aprobacion.

### Paso 7: Modo cooperativo (hasta 4 jugadores simultaneos)
Mientras transmites, veras la tarjeta **Jugadores conectados (N/4)**:
- Todos comparten un unico encoder de GPU y una unica captura de audio WASAPI.
- Cada jugador con mando recibe su propio mando virtual Xbox 360 independiente (hasta 4).
- Desde esa tarjeta puedes cambiar permisos en vivo para cada jugador: **`Solo ver`**, **`Mando`**, **`Teclado+Mouse`** o **`Completo`**.
- Tambien puedes pulsar **Expulsar** para desconectar a un jugador al instante.

### Ajustes recomendados del Host (icono de engranaje)
- **Monitor:** elige que pantalla transmitir si tienes varios monitores.
- **Encoder:** dejalo en `auto` (usa `NATIVE_DXGI_MF` por hardware con color BT.709 Studio y CBR; usa FFmpeg AMF solo como respaldo).
- **Salida de microfono remoto:** si quieres recibir voz desde el microfono del cliente, elige un dispositivo de salida WASAPI (por ejemplo un cable de audio virtual). Dejalo vacio si no lo necesitas.
- **General -> Minimizar a la bandeja al cerrar:** si cierras la ventana con la `X`, el Host sigue corriendo junto al reloj de Windows.
- **General -> Iniciar con Windows:** arranca VikingoStream automaticamente al encender tu PC (sin permisos de administrador).
- **General -> Asociar `.vikingo` y `vikingo://`:** permite abrir perfiles y enlaces con doble clic.
- **General -> Buscar actualizaciones:** consulta el ultimo Release en GitHub.

---

## 4. Conectarte desde otra PC o laptop Windows (Cliente)

### Paso 1: Abre VikingoStream en modo Cliente
1. Copia `VikingoStream.exe` a la segunda PC o laptop y abrelo.
2. En la pantalla diagonal inicial, elige **Conectar a un PC (Cliente)**.

### Paso 2: Elige como conectarte
- **Opcion A - Con tu cuenta (1 clic, recomendada):** pulsa **Iniciar sesion** arriba a la derecha con la misma cuenta del Host. En **Tus equipos** veras tu PC (con etiqueta `Mi cuenta`) y tu telefono Android (si esta transmitiendo). Pulsa **Conectar**.
- **Opcion B - Con codigo corto:** pulsa **Unirse con codigo**, escribe el codigo y tu nombre, y espera a que el Host pulse **Permitir**. La sesion abrira automaticamente.
- **Opcion C - Sin cuenta / red local:** pulsa **+ Agregar** y elige:
  - **Importar archivo `.vikingo`**
  - **Pegar enlace `vikingo://`**
  - **Agregar PC manual (LAN)** escribiendo la IP local del Host (ejemplo: `192.168.0.150`) y el mismo token.

### Paso 3: Ajusta calidad de video y audio (icono de engranaje -> Video y Audio)

| Preset | Resolucion / FPS | Bitrate | Cuando usarlo |
|---|---|---|---|
| **LAN Ultra** | 1080p · 60 FPS | 35 Mbps fijo | En casa por cable Ethernet o buen Wi-Fi 5 GHz. |
| **Wi-Fi Remoto** | 1080p · 60 FPS | 18 Mbps fijo | Otra casa o Wi-Fi con buena subida en el Host. |
| **Datos 4G** | 720p · 60 FPS | 8 Mbps adaptativo | Datos moviles o conexiones inestables (con piso configurable). |

Opciones adicionales:
- **Resolucion y FPS:** `720p` o `1080p`, y `30`, `60` o `120 FPS`.
- **Bitrate fijo (por defecto):** evita bajones bruscos de nitidez y artefactos. El bitrate adaptativo es opcional.
- **Codec HEVC (H.265):** opcional. Si tu GPU o decodificador no lo soporta por hardware, vuelve automaticamente a H.264.
- **VSync:** activado por defecto para eliminar tirones al girar la camara (micro-stutter).
- **Microfono remoto:** desactivado por defecto. Activalo solo si configuraste una salida dedicada en el Host para evitar eco.
- **Mandos:** DualShock 4 (USB y Bluetooth), DualSense, Xbox y genericos. La vibracion (rumble) funciona automaticamente si el mando/driver lo soporta.

### Atajos de teclado durante la sesion en Windows

| Atajo | Funcion |
|---|---|
| `F11` o `Alt+Enter` | Entrar o salir de pantalla completa. |
| `Shift+F1` | Mostrar u ocultar la tarjeta de ayuda rapida con el estado de cada modo. |
| `Shift+F2` | Alternar entre mouse de escritorio (absoluto) y mouse de juego (relativo, Raw Input para shooters). |
| `Shift+F3` | Activar o desactivar **Modo Inmersion** (envia `Alt+Tab`, tecla `Windows` y atajos del sistema al Host). |
| `Shift+F4` | Mostrar u ocultar el HUD (FPS, Mbps, RTT, tiempo de decodificacion, perdida y calidad de red). |
| `Shift+F5` | Mostrar u ocultar la barra lateral Android (cuando controlas un telefono). |
| `Ctrl+Rueda` | Zoom de 2 dedos sobre el cursor (cuando controlas un telefono Android). |
| `Shift+F12` | Desconectar la sesion y liberar teclas, cursor y mando. |

> **Nota sobre teclado espanol:** el atajo para cerrar NO es `Ctrl+Alt+Q`, asi que puedes escribir `@` (`AltGr+Q`) y usar combinaciones `Ctrl+Shift+F*` en el equipo remoto sin cerrar la sesion.

---

## 5. Usar Android o Android TV para controlar tu PC (Cliente Android)

Compatible con Android 9 o superior (telefonos, tablets y televisores / cajas Android TV).

### Paso 1: Instala `VikingoStream-Android.apk`
- En **telefono o tablet:** descarga el APK desde GitHub Releases y abrelo. Si Android lo pide, activa **Permitir desde esta fuente / Instalar apps desconocidas**.
- En **Android TV:** pasa el APK por USB o con una app de transferencia de archivos (por ejemplo *Send Files to TV*) e instalalo con un explorador de archivos.

### Paso 2: Empareja tu mando (opcional, para jugar)
- Conecta tu mando Bluetooth (DualShock 4, DualSense, Xbox o generico) o USB en los ajustes de Android antes de abrir la sesion.

### Paso 3: Conecta a tu PC
1. Abre **VikingoStream** y asegurate de estar en la pestana **Cliente**.
2. Elige tu metodo:
   - **Iniciar sesion** (arriba a la derecha) con tu cuenta VikingoCloud y pulsa **Conectar** en tu PC.
   - **Unirse con codigo:** introduce el codigo corto y tu nombre, y acepta en el PC Host.
   - **Enlace o perfil:** abre un enlace `vikingo://`, importa un archivo `.vikingo` o agrega la IP LAN de tu PC con el boton `+`.

### Paso 4: Ajustes de calidad en Cliente Android
Toca el icono de engranaje arriba a la derecha:
- Elige **LAN Ultra**, **Wi-Fi Remoto** o **Datos 4G**.
- Activa **HEVC** solo si tu telefono o TV soporta decodificacion HEVC fluida por hardware.

### Controles tactiles, raton, proporcion y orientacion

Durante la transmision veras un boton discreto de menu (tres puntos) en la esquina superior derecha. Desde ahi puedes cambiar en vivo:

- **HUD:** mostrar u ocultar las metricas de conexion.
- **Control: Modo Tactil vs Modo Raton:**

| Gesto | Modo Tactil (directo) | Modo Raton (trackpad con cursor visual 1:1) |
|---|---|---|
| Un toque | Clic izquierdo en ese punto | Clic izquierdo donde esta la flecha |
| Arrastrar 1 dedo | Arrastrar absoluto | Mover el cursor de forma relativa |
| Pulsacion larga | Clic derecho | Mantener pulsado clic izquierdo (arrastrar ventanas) |
| Toque con 2 dedos | Clic derecho | Clic derecho |
| Arrastrar 2 dedos | Scroll (rueda del mouse) | Scroll (rueda del mouse) |

- **Ajuste de imagen:**
  - **Proporcional (16:9):** muestra toda la pantalla de tu PC sin deformar ni cortar nada (con bandas negras simetricas en pantallas panoramicas 20:9).
  - **Llenar pantalla:** recorta de forma proporcional para ocupar toda la pantalla del telefono.
- **Orientacion:** alterna entre **`Horizontal`**, **`Automatico`** y **`Vertical`** (se guarda para tu proxima sesion).
- **Teclado:** abre un cuadro rapido para escribir y enviar texto al PC.
- **Android TV / mando:** usa las flechas o D-pad para moverte por los botones y `OK` / `A` para confirmar. Dentro de la sesion, pulsa **`Atras`** en el control remoto para abrir el menu rapido.

---

## 6. Ver y controlar tu telefono Android desde tu PC (Host Android)

El mismo `VikingoStream-Android.apk` permite convertir tu telefono en Host para verlo y manejarlo desde Windows.

### Paso 1: Abre la pestana Host en el telefono
- Abre **VikingoStream** en tu telefono y selecciona **Host** en la barra superior.
- Si quieres conectarte desde cualquier red o que aparezca en tu PC automaticamente, pulsa **Iniciar sesion** con tu misma cuenta VikingoCloud.

### Paso 2: Activa el control remoto (Accesibilidad, una sola vez)
Si ves una tarjeta con borde ambar que dice **`Solo ver · Control remoto desactivado`**, significa que puedes ver la pantalla y usar volumen, pero **todavia no puedes controlar mouse ni teclado**. Para activarlo:

1. Pulsa el boton azul **`Activar control remoto ->`**.
2. **Si tienes Android 13 o superior** (la primera vez el sistema bloquea Accesibilidad para APKs externos):
   - Pulsa **`1. Info de la app (Android 13+: ajustes restringidos)`**.
   - Toca el menu de **tres puntos** (arriba a la derecha) y elige **`Permitir ajustes restringidos`**. Confirma con tu huella o PIN.
   - Vuelve a VikingoStream.
3. Pulsa **`2. Abrir Accesibilidad`**.
4. Busca **VikingoStream**, entra y activa el interruptor.
5. Al volver a la app veras la insignia verde **`Control remoto activo · Mouse y teclado listos`**.

### Paso 3: Ajustes del Host Android (opcional)
Pulsa **Ajustes del Host** antes de transmitir:

| Ajuste | Opciones | Recomendacion |
|---|---|---|
| **Nombre** | Texto libre | Pon un nombre claro (ej. `Mi Telefono`). |
| **Bitrate Host Android** | `2`, `4`, `6`, `8` o `12 Mbps` | `4 Mbps` por defecto funciona estable en cualquier Wi-Fi. En Wi-Fi 5 GHz local puedes subir a `8` o `12 Mbps` para mas nitidez. |
| **FPS Host Android** | `30` o `60 FPS` | `60 FPS` para fluidez; `30 FPS` si quieres ahorrar bateria. |
| **Resolucion maxima** | `960p (rapido)` o `1280p (nitido)` | `1280p` es ideal; usa `960p` en equipos antiguos o redes lentas. |
| **Mantener pantalla encendida (atenuada)** | Activado / Desactivado | Dejalo **activado** para evitar que el telefono se bloquee solo por inactividad. |
| **Audio interno del telefono (Android 10+)** | Activado / Desactivado | Captura musica, videos y juegos del telefono hacia tu PC (pide permiso de microfono por requisito de Android `AudioPlaybackCapture`). |

> **Por que el bitrate por defecto en Android es `4 Mbps` y en PC es `35 Mbps`?**
> Porque la pantalla reescalada del telefono (`592x1280`) tiene casi tres veces menos pixeles que `1920x1080` y los chips Wi-Fi moviles sufren picos de latencia (bufferbloat) si envian `35 Mbps` constantes por radio. En Wi-Fi 5 GHz, `8-12 Mbps` equivalen visualmente a un stream muy nitido sin disparar el calor ni el delay.

### Paso 4: Inicia la transmision en el telefono
1. Pulsa **Iniciar transmision**.
2. Acepta el permiso de audio si Android lo solicita.
3. En el aviso del sistema **"Share your screen with VikingoStream?"**, cambia la lista desplegable a **`Share entire screen` (Compartir pantalla completa)** y confirma.

### Paso 5: Conectate desde tu PC Windows
1. Abre `VikingoStream.exe` en modo **Cliente**.
2. Si ambos tienen la misma cuenta, tu telefono aparecera en **Tus equipos** con insignia **`Mi cuenta`** y subtitulo **`Android`**. Pulsa **Conectar**.
3. Si prefieres sin cuenta, pulsa **Compartir acceso** en el telefono para generar un **Codigo rapido**, **Codigo permanente** o copiar el enlace **`vikingo://`**.

### Barra lateral Android de 9 botones en Windows

Al conectarte a un telefono Android aparece automaticamente una barra flotante a la derecha (puedes ocultarla o mostrarla con **`Shift+F5`**):

| Boton | Accion |
|---|---|
| **`+` (`Vol +`)** | Subir volumen multimedia (funciona incluso sin Accesibilidad). |
| **`-` (`Vol -`)** | Bajar volumen multimedia (funciona incluso sin Accesibilidad). |
| **`Notif`** | Desplegar el panel de notificaciones. |
| **`Atras`** | Boton Atras de Android. |
| **`Inicio`** | Volver a la pantalla de inicio. |
| **`Apps`** | Abrir selector de apps recientes. |
| **`P` (`Pegar`)** | Pegar el contenido del portapapeles en el campo de texto activo. |
| **`Rotar`** | Alternar la orientacion del telefono entre vertical y horizontal en vivo (se restaura sola al detener el Host). |
| **`Bloquear`** | Bloquear la pantalla (o encenderla si estaba apagada en Android 9-14). |

### Teclado y mouse completos desde Windows hacia Android

- **Teclado espanol real:** envia caracteres Unicode directamente (`áéíóúñÁÉÍÓÚÑ¡¿`, `.`, `/`, `:`, `@`, `-`, `_`, `?`, comillas, emojis y simbolos).
- **Enviar busquedas y URLs:** `Enter` ejecuta la accion real del teclado virtual (`ACTION_IME_ENTER`), enviando busquedas en Google y direcciones en Chrome.
- **Edicion y navegacion:** `Retroceso`, `Suprimir` (borra hacia adelante), flechas `Izquierda` / `Derecha`, `Inicio` y `Fin` (manten `Shift` para seleccionar texto).
- **Portapapeles real:** `Ctrl+A` (seleccionar todo), `Ctrl+C` (copiar al portapapeles del telefono y de Windows), `Ctrl+X` (cortar) y `Ctrl+V` (pegar desde el portapapeles).
- **Mouse y gestos:** clic izquierdo (tap inmediato de 15 ms), arrastrar en vivo (scroll y arrastre de barras/notificaciones), clic derecho = Atras, clic central = Inicio, rueda = scroll rapido, **`Ctrl+Rueda`** = zoom de 2 dedos sobre el cursor.

> **Limitacion de Android 15 QPR1+ al bloquear el telefono:**
> Desde Android 15 QPR1 (y capas como HiOS), el propio sistema operativo revoca automaticamente el permiso `MediaProjection` si pulsas manualmente el boton fisico de bloqueo/apagado. Ninguna app sin root ni ADB puede evitarlo. Mantener activado **Mantener pantalla encendida (atenuada)** evita cortes por inactividad.

---

## 7. Solucion de problemas frecuentes (FAQ)

- **No puedo controlar mi telefono Android desde el PC (ni tactil ni botones):**
  Revisa la pestana **Host** en tu telefono. Si muestra la tarjeta ambar **`Solo ver · Control remoto desactivado`**, sigue los 2 pasos de Accesibilidad de la [Seccion 6](#paso-2-activa-el-control-remoto-accesibilidad-una-sola-vez).
- **En Android 13+ el interruptor de Accesibilidad sale gris o bloqueado:**
  Abre **Info de la app** (boton `1.` en el dialogo de VikingoStream), toca el menu de tres puntos arriba a la derecha y selecciona **Permitir ajustes restringidos**. Luego vuelve a **Accesibilidad** y activa VikingoStream.
- **El Host Android se apaga cuando presiono el boton de apagar pantalla:**
  Si la etiqueta superior dice `MediaProjection detenida por el sistema`, es la proteccion de **Android 15 QPR1+** mencionada arriba. Deja activo **Mantener pantalla encendida (atenuada)** y no presiones el boton fisico de bloqueo mientras transmites.
- **En el PC mi telefono dice `"Mi cuenta"` pero estoy en el mismo Wi-Fi:**
  `"Mi cuenta"` solo indica que viene de tu lista sincronizada. Pulsa **`Shift+F4`** dentro de la sesion: si dice **`[LAN]`**, el video esta viajando directo por tu Wi-Fi local.
- **El mando no responde en juegos de PC:**
  Verifica que instalaste **`ViGEmBus_Setup.exe`** en la PC que transmite (**Host**) y reinicia el Host.
- **La imagen se corta o pixela con datos moviles (4G/5G):**
  Cambia el preset de calidad a **Datos 4G (720p60 · 8 Mbps)** en **Ajustes -> Video y Audio**.
- **No conecta en la misma red local (LAN):**
  Revisa el Firewall de Windows (permite `VikingoStream.exe` en **Redes privadas**, puerto `38800` TCP/UDP). Si usas VPN (por ejemplo Windscribe), activa la opcion **Allow LAN Traffic**.
- **Quiero borrar un equipo viejo o duplicado de mi cuenta:**
  En **Cliente -> Tus equipos**, pulsa el icono de papelera en la tarjeta del equipo y confirma.
- **No encuentro como salir de la sesion:**
  En PC pulsa **`Shift+F12`**. En Android pulsa el boton de tres puntos (arriba a la derecha) o el boton **`Atras`** en Android TV y selecciona **Desconectar**.

---

## 8. Seguridad y privacidad

LAN directa clasica sin VPS transmite en texto plano. VikingoCloud almacena perfiles con tokens de conexion. Consulta [modelo de amenazas y captura Wireshark](SECURITY.md) y [mediciones y limites](BENCHMARKS.md).

- **Cifrado extremo a extremo (E2E):** el intercambio de claves usa **X25519 efimero + HKDF-SHA256** y los datos de video, audio, teclado, mouse y mando se cifran con **ChaCha20-Poly1305** con proteccion anti-replay de 64 paquetes.
- **Relay ciego:** incluso cuando la conexion pasa por `RELAY`, el servidor VPS solo reenvia paquetes cifrados (`VKR1`) y no puede ver tu pantalla ni tus teclas.
- **Cuentas protegidas:** `vikingo-cloud` almacena claves con **Argon2id**, sesiones de 30 dias y proteccion contra fuerza bruta (`HTTP 429`). En Windows, el token local se guarda cifrado con **DPAPI**.
- **Aprobacion manual:** los codigos cortos nunca entregan credenciales hasta que el dueno del Host pulsa **Permitir**.
- **Cuida tus archivos privados:** los archivos `.vikingo`, enlaces `vikingo://` y archivos `.ini` contienen credenciales de acceso. Compartelos solo en privado y nunca los subas a repositorios publicos.

---

## 9. Referencia tecnica, compilacion y auto-hospedaje

### Arquitectura del repositorio

| Componente | Descripcion |
|---|---|
| `crates/vikingo-proto` | Mensajes de control, cabeceras UDP (`VKU1`, `MAX_UDP_PAYLOAD = 1140`), reensamblaje Annex B, PCM 48 kHz, E2E (`VKE1`/`VKH1`/`VKR1`), canal UDP fiable, perfiles `.vikingo` y `vikingo://`. |
| `crates/vikingo-host` | Servidor multicliente (hasta 4), captura DXGI + shader HLSL BGRA a NV12 BT.709 Studio + Media Foundation CBR (respaldo FFmpeg AMF), WASAPI loopback, `SendInput`, 14 cursores y ViGEmBus. |
| `crates/vikingo-client` | Decodificador `HW_D3D11` (shader HLSL NV12 BT.709), VSync, WASAPI render + microfono opcional, Raw Input, HID DualShock 4/DualSense + `gilrs`, HUD, barra lateral Android de 9 botones. |
| `crates/vikingo-app` | Unico binario portable `VikingoStream.exe` (`+crt-static`, `windows_subsystem = "windows"`, 0 DLLs externas) con WebView2 embebido, tray, inicio con Windows y actualizador. |
| `crates/vikingo-rendezvous` | Servidor ligero UDP de STUN, matchmaking, hole punching y relay ciego E2E (puerto `38810/udp`). |
| `crates/vikingo-cloud` | API Axum + SQLite bundled (`https://stream.vikingonet.com`, puerto interno `38820`) para cuentas, sincronizacion y codigos cortos. |
| `android/` | App nativa Java 17 puro (`com.vikingonet.vikingostream`, `minSdk 28`, `targetSdk 36`), sin Gradle, NDK ni JARs externos. |

### Compilar desde codigo fuente

**Windows / Rust** (desde la raiz del proyecto en PowerShell 5.1):

```powershell
cargo fmt --all
cargo test
cargo build --release
```

El ejecutable final queda en `target\release\VikingoStream.exe`.

**Android** (usando JDK 17 y Android SDK Build Tools `36.0.0`):

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File android\build-apk.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File android\tests\run.ps1
```

**Servidores Linux (auto-hospedaje en VPS Ubuntu 24.04):**

Consulta [deploy/VPS_DEPLOY.md](deploy/VPS_DEPLOY.md) para desplegar `vikingo-rendezvous` y `vikingo-cloud` con `systemd` y HTTPS via Caddy.

### Principales flags CLI de `VikingoStream.exe`

| Flag | Uso |
|---|---|
| `--role host\|client` | Inicia directamente en modo Host o Cliente. |
| `--bind IP:PUERTO` | Host: direccion de escucha (defecto `0.0.0.0:38800`). |
| `--host IP:PUERTO` | Cliente: direccion LAN directa del Host. |
| `--token TOKEN` | Ambos: token de sesion identico. |
| `--encoder auto\|native\|ffmpeg` | Host: seleccion de encoder (`auto` por defecto). |
| `--monitor IDX` / `--list-monitors` | Host: seleccion o listado de monitores DXGI. |
| `--fps 30\|60\|120`, `--bitrate MBPS` | Cliente: FPS y bitrate manual fijo. |
| `--resolution 720p\|1080p`, `--codec h264\|hevc` | Cliente: resolucion y codec preferido. |
| `--adaptive-bitrate --min-bitrate MBPS` | Cliente: bitrate adaptativo opcional con piso minimo. |
| `--no-vsync`, `--no-audio`, `--no-input`, `--no-gamepad`, `--no-clipboard` | Desactivar subsistemas especificos. |
| `--mic --mic-device "Nombre"` | Cliente: enviar microfono remoto. |
| `--mic-output-device "Nombre"` | Host: salida WASAPI para microfono remoto. |
| `--vps HOST:38810 --host-id ID --vps-secret SECRETO` | Ambos: habilitar conexion remota E2E. |
| `--transport auto\|lan\|p2p\|relay` | Cliente: forzar una ruta E2E para diagnostico (`--force-relay` = `relay`). |
| `--bench-secs 5` / `--mode load-test --mbps 30 --secs 10` | Pruebas de rendimiento sin ventana. |

### Documentacion adicional

- [GUIA_USUARIO.md](GUIA_USUARIO.md): guia resumida paso a paso.
- [ROADMAP.md](ROADMAP.md): historial completo de versiones (v1.0 a v2.8.0) y hoja de ruta Linux (`v3.0`).
- [SPEC_LOCK.md](SPEC_LOCK.md): invariantes tecnicos de latencia, red y arquitectura.
- [deploy/VPS_DEPLOY.md](deploy/VPS_DEPLOY.md): guia de despliegue de `vikingo-rendezvous` y `vikingo-cloud` en VPS.
