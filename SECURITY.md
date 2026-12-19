# Seguridad y auditoria abierta

## Reporte coordinado

Se admite la serie v2.7.x. Reporta vulnerabilidades de forma privada mediante [GitHub Security Advisories](https://github.com/VikingoK150/VikingoStream/security/advisories/new). Objetivos: acuse en siete dias, evaluacion inicial en 14 dias y coordinacion de una correccion y divulgacion con el investigador, idealmente dentro de 90 dias. Los plazos son objetivos, sujetos a complejidad. Para cuestiones generales y revisiones sin informacion explotable, abre un Issue.

## Modelo de amenazas y limites

- Las sesiones configuradas con VPS/E2E, incluidas las de cuenta VikingoCloud, cifran el trafico entre pares en las tres rutas LAN, P2P y RELAY. X25519 efimero, HKDF-SHA256 con sal ligada al token de sesion y dos nonces de 16 bytes, ChaCha20-Poly1305 con claves por direccion, cabecera autenticada VKE1 y ventana antirreplay de 64 paquetes.
- LAN directa clasica por IP (puerto 38800, sin VPS) transmite control y medios en texto plano por compatibilidad de Etapa 1. En redes no confiables utiliza VPS/E2E.
- Rendezvous observa IP/puertos publicos y privados, host_id, trafico/tamaños/tiempos, vps_secret (en JSON VKRD sin cifrar) y relay_token. VKR1 tiene 12 bytes: magia de 4 y token de ruta de 8. El relay no recibe el token E2E ni claves derivadas en su protocolo. VKE1 expone ademas identificador de sesion y contador autenticados. VKH1 transporta claves publicas y nonces, y una prueba de posesion cifrada en la respuesta.
- VikingoCloud es una frontera de confianza distinta: recibe y almacena profile_json con el token E2E para sincronizacion y acceso aprobado, protegido en transito por HTTPS. Un servidor Cloud comprometido puede conocer ese token; la confidencialidad frente al Cloud y un atacante activo con dicho token no esta garantizada. El secreto X25519 efimero no se distribuye al Cloud o relay; conocer un token por si solo no descifra una captura pasiva anterior.
- El cifrado no protege un extremo comprometido, tokens adivinables, metadatos o disponibilidad. Android usa BigInteger y codigo Java propio para primitivas criptograficas; su resistencia a canales laterales no se ha demostrado.
- Aun no existe auditoria criptografica externa de terceros. Invitamos a la comunidad a revisar, reproducir y reportar hallazgos.

## Mapa de auditoria

Conteo de lineas en el commit 319cda6, recorrido inicial de aproximadamente 30 minutos, no una auditoria completa.

| Archivo | Lineas | Responsabilidad |
|---|---:|---|
| [crypto.rs](crates/vikingo-proto/src/crypto.rs) | 196 | X25519, HKDF, ChaCha20-Poly1305, VKE1, ventana 64, envoltura VKR1 |
| [Crypto.java](android/src/com/vikingonet/vikingostream/proto/Crypto.java) | 70 | Java 17, RFC 7748, HKDF, ChaCha20-Poly1305 interoperable |
| [rendezvous.rs](crates/vikingo-proto/src/rendezvous.rs) | 77 | Mensajes VKRD |
| [main.rs](crates/vikingo-rendezvous/src/main.rs) | 347 | Matchmaking, descubrimiento IP publica y relay sin descifrado |
| [remote.rs](crates/vikingo-proto/src/remote.rs) | 782 | Cascada y handshake VKH1 autenticado |
| [Cloud](crates/vikingo-cloud/src/main.rs) | | Credenciales y almacenamiento de perfiles; revisar frontera de confianza |

## Captura local reproducible

Compila con cargo build --release. En Wireshark elige el adaptador Npcap Loopback, inicia captura y usa este filtro de visualizacion: `udp.port == 38810`. Ejecuta en tres terminales de PowerShell:

```powershell
.\target\release\vikingo-rendezvous.exe --bind 127.0.0.1:38810
.\target\release\VikingoStream.exe --role host --bind 127.0.0.1:38800 --vps 127.0.0.1:38810 --host-id audit-local --token audit-demo-only
.\target\release\VikingoStream.exe --role client --vps 127.0.0.1:38810 --host-id audit-local --token audit-demo-only --force-relay
```

Usa solo datos ficticios. Copia VIKINGO_AUDIT_CANARY_9941 al portapapeles y cambia el contenido de pantalla mientras se transmite. Guarda captura.pcapng. Deten los procesos.

1. Observa VKRD (JSON, sin token de sesion E2E, aunque puede llevar vps_secret). VKH1 ocupa al menos 54 bytes en el interior de VKR1 durante RELAY.
2. Tras el establecimiento, VKR1 + relay_token de 8 bytes + VKE1 (cabecera de 20 bytes) + ciphertext + etiqueta de 16 bytes. El handshake es una excepcion a la estructura de datos cifrados.
3. Busca el canario y marcas H.264 dentro de datagramas VKR1, en ASCII o hex.

```powershell
tshark -r captura.pcapng -Y "udp.port == 38810" -T fields -e data.data
$rows = @(tshark -r captura.pcapng -Y 'udp.port == 38810 && udp.payload[0:4] == 56:4b:52:31' -T fields -e udp.payload)
$canary = [BitConverter]::ToString([Text.Encoding]::ASCII.GetBytes('VIKINGO_AUDIT_CANARY_9941')).Replace('-','')
$rows.Count
@($rows | Where-Object { ($_ -replace ':','') -match $canary }).Count
@($rows | Where-Object { ($_ -replace ':','') -match '0000000167|0000000165' }).Count
```

Espera filas positivas y cero coincidencias del canario y de las marcas (una coincidencia aleatoria corta es posible). Son expectativas experimentales, no resultados de una captura ejecutada ni una prueba formal de seguridad.

4. Repite con captura nueva, deteniendo la sesion anterior y ejecutando Host sin VPS y Cliente con IP directa:

```powershell
.\target\release\VikingoStream.exe --role host --bind 127.0.0.1:38800 --token audit-demo-only
.\target\release\VikingoStream.exe --role client --host 127.0.0.1:38800 --token audit-demo-only
```

Filtro `udp.port == 38800`: se esperan cabeceras VKU1 y datos H.264 Annex B (los start codes pueden ser de 3 o 4 bytes y cruzar fragmentos). Control TCP tambien viaja en claro: filtro `tcp.port == 38800`. No publiques capturas de sesiones reales.

## Integridad y compilaciones

Descarga [SHA256SUMS.txt y los tres archivos](https://github.com/VikingoK150/VikingoStream/releases/tag/v2.7.3) a una carpeta. Windows:

```powershell
Get-Content SHA256SUMS.txt | ForEach-Object {
    $hash,$name = $_ -split '  ',2
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $name).Hash -ne $hash) { throw "Hash incorrecto: $name" }
    "OK $name"
}
```

Linux y macOS con GNU coreutils: `sha256sum -c SHA256SUMS.txt`; macOS tambien permite `shasum -a 256 -c SHA256SUMS.txt`.

Consulta [Actions](https://github.com/VikingoK150/VikingoStream/actions) y los workflows de [CI](.github/workflows/ci.yml) y [Release](.github/workflows/release.yml). Comprueba commit, tag y logs; las futuras compilaciones publicadas incluyen hashes y, cuando GitHub lo permite, attestation de procedencia. Los hashes de v2.7.3 corresponden a archivos existentes; no constituyen una compilacion reproducible bit a bit ni firma comercial.
