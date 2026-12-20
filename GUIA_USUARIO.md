# Guia de Usuario de VikingoStream

## VikingoStream v2.8.0

- Cambio de monitor durante la sesión: Shift+F6 en Windows, menú de sesión en Android y botón del Host Windows. Requiere dos salidas DXGI activas y permiso de teclado/ratón.
- Modo privacidad del Host Windows: activación en vivo desde la tarjeta Host o con `--privacy-mode`. Requiere exclusión de captura de Windows 10 2004 o superior. Ctrl+Alt+Shift+P desactiva la ventana local de emergencia.
- Fuente de audio: sistema completo por defecto; opción de aplicación visible mediante WASAPI Process Loopback (`--audio-pid PID`, compilación Windows 20348 o superior). Si falla la activación, se usa el sistema completo.
- Las salidas DXGI asociadas a controladores virtuales conocidos aparecen con la etiqueta (Virtual). Se requiere que el controlador y la salida ya estén disponibles en Windows.

Próximas versiones: v2.9 (multitáctil real, cliente Web/WebCodecs y HEVC 4:4:4 opcional); v3.0 (Host y Cliente Linux nativos).


Guia paso a paso para personas que nunca han usado VikingoStream. Al terminar de leerla sabras que archivos necesitas, como transmitir desde tu PC (Host) y como conectarte desde otra PC, laptop o dispositivo Android.

---

## 1. Que es VikingoStream y que puedes hacer con el

VikingoStream te permite ver y controlar tu PC principal desde otro equipo, dentro de tu casa o por Internet, con imagen fluida y baja latencia.

- Video en 1080p o 720p a 30, 60 o 120 FPS (con aceleracion por hardware).
- Audio del PC en tiempo real y opcion de enviar microfono desde el cliente.
- Control completo de teclado, mouse (modo escritorio y modo juego) y portapapeles de texto.
- Hasta 4 jugadores simultaneos en modo cooperativo, cada uno con su propio mando virtual Xbox 360.
- Conexion cifrada extremo a extremo (E2E): nadie mas puede ver tu pantalla, audio ni teclas, ni siquiera el servidor que ayuda a conectar los equipos.
- Funciona sin abrir puertos en el router y sin instalar VPNs externas usando tu cuenta en `https://stream.vikingonet.com`, o 100% sin cuenta en red local con archivos `.vikingo`, enlaces `vikingo://` o codigo QR.

---

## 2. Archivos de distribución de v2.8.0

Para un usuario normal bastan los dos archivos sueltos publicados en el Release:

- **`VikingoStream.exe`**: unico ejecutable portable para Windows 10/11 (Host y Cliente, sin DLLs externas).
- **`VikingoStream-Android.apk`**: instalador unico para celular, tablet y Android TV (Host y Cliente).

Si prefieres bajar todo junto (incluyendo el instalador opcional de mandos virtuales y los binarios de servidor), descarga **`VikingoStream.zip`**, organizado en tres carpetas:

| Ruta en el ZIP | Para que sirve | Necesitas tocarlo? |
|---|---|---|
| `PC/VikingoStream.exe` | App principal para Windows (Host y Cliente). | Si, es el unico programa que abres en PC. |
| `PC/ViGEmBus_Setup.exe` | Instalador oficial del controlador de mando virtual Xbox 360 (ViGEmBus v1.22.0, firmado por Nefarius). | Solo en la PC que transmite (Host), una sola vez, si quieres usar mandos. |
| `PC/LEEME.txt` | Resumen rapido de uso. | Opcional. |
| `Android/VikingoStream-Android.apk` | App nativa para celular, tablet y Android TV (Host y Cliente). | Si, instalala en tu dispositivo Android. |
| `Servidor-Propio/vikingo-rendezvous.exe` | Servidor de enlace y relay cifrado para auto-hospedar en un VPS. | No, un usuario normal no necesita abrirlo. |
| `Servidor-Propio/vikingo-cloud.exe` | Servidor de cuentas y codigos cortos para auto-hospedar en un VPS. | No, un usuario normal no necesita abrirlo. |

---

## 3. Como transmitir desde tu PC principal (Host)

1. **Extrae el ZIP en una carpeta fija**, por ejemplo `C:\VikingoStream\`. No lo ejecutes desde dentro del archivo comprimido.
2. **Instala el controlador de mandos (una sola vez):** si planeas jugar con mandos desde la laptop o Android, haz doble clic en `ViGEmBus_Setup.exe` y completa la instalacion. Si no tienes mandos, puedes saltarte este paso.
3. **Abre `VikingoStream.exe`.** En la pantalla inicial dividida en diagonal, elige **Transmitir este PC (Host)**.
4. **Crea o inicia sesion en tu cuenta (recomendado):**
   - Pulsa el boton de cuenta en la esquina superior derecha (**Iniciar sesion**).
   - Selecciona crear cuenta e ingresa tu correo y una clave de al menos 8 caracteres.
   - Con esto la app configura automaticamente la conexion remota por Internet sin que tengas que escribir direcciones IP, puertos ni secretos.
5. **Inicia la transmision:** pulsa **Iniciar transmision**. El indicador de estado cambiara a verde (`En linea · VPS` si usas cuenta, o `En linea · LAN` si estas solo en red local).
6. **Comparte el acceso (opcional, para invitar a otra persona o equipo sin tu cuenta):**
   - Pulsa **Compartir acceso** en la tarjeta principal del Host.
   - **Codigo rapido:** genera un codigo temporal valido por 15 minutos y un solo uso.
   - **Codigo permanente:** genera un codigo corto fijo (ejemplo: `A542`) que puedes copiar, regenerar o revocar cuando quieras.
   - **QR y enlace:** muestra un codigo QR offline o copia un enlace `vikingo://` privado.
   - **Archivo `.vikingo`:** exporta un archivo con todos los ajustes para abrirlo en otro equipo sin cuenta.
   - Por seguridad, cada vez que alguien intente entrar con un codigo corto aparecera un aviso en el Host con su nombre y botones **Rechazar** y **Permitir**. Nadie entra sin tu aprobacion.
7. **Controla a los jugadores conectados (opcional):**
   - Mientras transmites, aparecera la tarjeta **Jugadores conectados (N/4)**.
   - Para cada persona puedes elegir permisos en vivo: `Solo ver`, `Mando`, `Teclado+Mouse` o `Completo`, y tambien puedes pulsar **Expulsar**.
8. **Deja tu PC lista siempre (opcional):**
   - Abre el icono de engranaje (**Ajustes**) -> pestana **General**.
   - Activa **Minimizar a la bandeja al cerrar** (si cierras con la `X`, sigue transmitiendo junto al reloj de Windows).
   - Activa **Iniciar con Windows** si quieres que quede listo cada vez que enciendas el PC.

---

## 4. Como conectarte desde otra PC o laptop (Cliente)

1. **Copia `VikingoStream.exe`** (o descomprime `VikingoStream.zip`) en la segunda PC o laptop y abrelo.
2. En la pantalla inicial diagonal, elige **Conectar a un PC (Cliente)**.
3. **Elige como conectarte:**
   - **Opcion A - Tus propios PCs (1 clic, mas facil):** pulsa **Iniciar sesion** arriba a la derecha con la misma cuenta del Host. Tu PC aparecera automaticamente en **Tus equipos** con indicador `En linea`. Pulsa **Conectar**.
   - **Opcion B - Invitado con codigo corto:** pulsa **Unirse con codigo**, escribe el codigo que te dio el dueno del Host (por ejemplo `A542`) y tu nombre. Espera en pantalla a que el Host pulse **Permitir** y la sesion abrira sola.
   - **Opcion C - Sin cuenta / modo offline:** pulsa **+ Agregar** y elige **Importar archivo .vikingo**, **Pegar enlace `vikingo://`** o **Agregar PC manual (LAN)** escribiendo la IP local del Host (ejemplo `192.168.0.150`).
4. **Ajusta la calidad si tu red lo necesita (opcional):**
   - Abre el icono de engranaje (**Ajustes**) -> pestana **Video y Audio**.
   - **LAN Ultra:** 1080p, 60 FPS, 35 Mbps, bitrate fijo (recomendado en casa con cable o buen Wi-Fi 5 GHz).
   - **Wi-Fi Remoto:** 1080p, 60 FPS, 18 Mbps, bitrate fijo.
   - **Datos 4G:** 720p, 60 FPS, 8 Mbps, bitrate adaptativo con piso minimo para evitar cortes.
   - Si usas un mando Bluetooth (DualShock 4, DualSense, Xbox o generico), emparejalo primero en Windows y la app lo detectara automaticamente.

### Atajos durante la sesion en PC

| Atajo | Funcion |
|---|---|
| `F11` o `Alt+Enter` | Entrar o salir de pantalla completa. |
| `Shift+F1` | Mostrar ayuda rapida de atajos. |
| `Shift+F2` | Cambiar entre mouse de escritorio y mouse de juego (para shooters en primera persona). |
| `Shift+F3` | Activar o desactivar Modo Inmersion (envia `Alt+Tab` y tecla `Windows` al PC remoto). |
| `Shift+F4` | Mostrar u ocultar el HUD (FPS, bitrate, RTT, perdida e indicador de senal de red). |
| `Shift+F5` | Mostrar u ocultar la barra lateral Android (cuando te conectas a un telefono). |
| `Ctrl+Rueda` | Zoom de 2 dedos en la pantalla remota (cuando te conectas a un telefono Android). |
| `Shift+F12` | Desconectar la sesion y liberar teclas/mando. |

Nota: el simbolo `@` (`AltGr+Q` en teclado espanol) funciona con normalidad y no cierra la sesion.

---

## 5. Como conectarte desde Android (celular, tablet o Android TV)

1. **Instala la app:** descarga `VikingoStream-Android.apk` en tu telefono, tablet o pasalo a tu Android TV por USB o una app de envio de archivos. Si Android pregunta, autoriza "Instalar apps desconocidas" para el navegador o explorador que estes usando.
2. **Empareja tu mando (si vas a jugar):** antes de abrir VikingoStream, conecta tu mando Bluetooth (DualShock 4, DualSense, Xbox o generico) desde los ajustes de Bluetooth de Android.
3. **Abre VikingoStream** y selecciona **Cliente**. La app funciona con pantalla tactil en celular/tablet y con control remoto (D-pad) o mando en Android TV.
4. **Conecta a tu PC:**
   - **Con tu cuenta:** inicia sesion con el mismo correo y clave del Host y pulsa **Conectar** en tu equipo.
   - **Con codigo corto:** pulsa **Unirse con codigo**, escribe el codigo y tu nombre, y espera a que el Host pulse **Permitir**.
   - **Con enlace o archivo:** pega o abre un enlace `vikingo://` o un perfil `.vikingo` compartido desde el Host.
5. **Elige el perfil segun tu red:**
   - En casa (Wi-Fi 5 GHz o cable Ethernet en Android TV): usa **LAN Ultra** o **Wi-Fi Remoto**.
   - Fuera de casa (datos moviles 4G/5G): usa **Datos 4G (720p60 · 8 Mbps)**.

### Controles y opciones en Cliente Android

- **Modo Tactil / Modo Raton:** desde el menu de sesion alterna entre toque directo o trackpad con cursor visual 1:1 (dos dedos = clic derecho, dos dedos arrastrar = scroll).
- **Ajuste de imagen:** cambia entre proporcion exacta **16:9** o **Llenar pantalla**.
- **Orientacion:** en el menu de sesion elige **Horizontal**, **Automatico** o **Vertical**.
- **Android TV / mando:** navega con las flechas o D-pad y confirma con `OK` / `A`. Durante la sesion, pulsa `Atras` para abrir el menu rapido.

---

## 6. Controlar tu telefono Android desde la PC (Host Android)

1. Abre `VikingoStream` en tu telefono y selecciona la pestana **Host**.
2. **Activa el control remoto (Accesibilidad, una sola vez):**
   - Si aparece la tarjeta ambar **Solo ver · Control remoto desactivado**, pulsa **Activar control remoto ->**.
   - En **Android 13 o superior**: pulsa primero **1. Info de la app**, toca el menu de tres puntos y elige **Permitir ajustes restringidos**.
   - Despues pulsa **2. Abrir Accesibilidad**, selecciona **VikingoStream** y activalo.
   - Nota: sin Accesibilidad puedes ver la pantalla y usar `Vol+`/`Vol-`, pero no mouse ni teclado.
3. **Ajusta calidad y audio (opcional):** en **Ajustes del Host** puedes elegir bitrate (`2`, `4`, `6`, `8` o `12 Mbps`), FPS (`30` o `60`), resolucion (`960p` o `1280p`), **Mantener pantalla encendida (atenuada)** y **Audio interno del telefono (Android 10+)**.
4. **Inicia la transmision:** pulsa **Iniciar transmision** y acepta compartir pantalla completa en Android.
5. **Conecta desde tu PC:** abre `VikingoStream.exe` en modo **Cliente**. Si iniciaste sesion con la misma cuenta, tu telefono aparecera en **Tus equipos** con etiqueta `Mi cuenta` y subtitulo `Android`. Pulsa **Conectar**.

### Barra lateral Android y teclado en PC

Cuando controlas un telefono desde Windows aparece una barra lateral flotante de 9 botones (puedes ocultarla/mostrarla con `Shift+F5`):

- `Vol +`, `Vol -`, `Notif`, `Atras`, `Inicio`, `Apps`, `Pegar`, `Rotar` (alterna vertical/horizontal en vivo y restaura al detener Host) y `Bloquear`.
- **Teclado completo:** soporta teclado espanol (tildes, `ñ`, simbolos), `Enter` para enviar busquedas/URLs, `Suprimir`, `Retroceso`, flechas/`Inicio`/`Fin` (con `Shift` para seleccionar) y `Ctrl+A`, `Ctrl+C`, `Ctrl+V` y `Ctrl+X`.
- **Zoom:** `Ctrl+Rueda` hace pellizco de 2 dedos sobre la posicion del cursor.

Nota sobre bloqueo de pantalla: en **Android 15 QPR1 o superior**, el propio sistema operativo revoca `MediaProjection` al bloquear manualmente la pantalla por seguridad. Mantener activado **Mantener pantalla encendida (atenuada)** evita cortes por inactividad.

---

## 7. Preguntas frecuentes y solucion rapida

- **La PC no reconoce mi mando:** verifica haber instalado `ViGEmBus_Setup.exe` en la PC que transmite (Host) y reinicia el Host.
- **La imagen se ve borrosa o va lenta por datos moviles (4G/5G):** cambia al preset **Datos 4G (720p60 · 8 Mbps)** en **Ajustes -> Video y Audio**.
- **Quiero borrar una PC vieja o duplicada de mi cuenta:** en **Cliente -> Tus equipos**, pulsa el icono de papelera (Eliminar) en la tarjeta correspondiente y confirma.
- **Quiero usar VikingoStream solo en casa sin crear cuenta:** funciona al 100%. No inicies sesion; en el Host pulsa **Compartir acceso -> Archivo .vikingo** (o **QR y enlace**) e importalo en el Cliente con **+ Agregar**.
- **Que pasa con mi privacidad:** todo el video, audio, teclas y movimientos de mando viajan cifrados de extremo a extremo. El servidor en la nube nunca tiene acceso al contenido de tu pantalla ni a tus teclas.
- **No veo una opcion para salir de la sesion:** en PC pulsa `Shift+F12`; en Android pulsa el boton flotante o el boton `Atras` y elige **Desconectar**.
