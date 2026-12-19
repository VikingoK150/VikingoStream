# Benchmarks reproducibles

Estas metricas son de pipeline software, NO glass-to-glass: faltan scanout del Host, cola DWM/compositor y scanout/respuesta del Cliente. No se han medido resultados fotograficos ni Moonlight o Parsec.

## Datos locales

Host y Cliente en el mismo equipo, loopback: Intel Core i7-12700KF, Radeon RX 6700 XT driver 32.0.21045.35002, Windows 11 Pro 10.0.26100, checkout 319cda6a653417c68c87bea8d7a01885fc53901b. Binario release existente. 1080p60 H.264, 20 Mbps solicitados, NATIVE_DXGI_MF/HW_D3D11.

| Modo | FPS | Mbps | cap_enc_ms (muestras Host) | RTT ms | dec_ms | ren_ms | drop | loss_pct |
|---|---:|---:|---|---:|---:|---:|---:|---:|
| LAN | 60.20 | 20.68 | 6.66 / 7.01 / 6.88 / 6.15 / 6.61 | 0.06 | 0.28 | 0.00 | 0 | 0.00% |
| RELAY E2E | 60.16 | 20.77 | 7.48 / 6.80 / 7.17 / 7.08 / 7.47 | 1.17 | 0.25 | 0.00 | 0 | 0.00% |

Salidas literales:

```text
[client-video] summary decoder_mode=HW_D3D11 vsync=true res=1920x1080 fps=60.20 mbps=20.68 rtt_ms=0.06 dec_ms=0.28 ren_ms=0.00 q=0 drop=0 loss_pct=0.00% aud_buf_ms=10.00 aud_underruns=2 audio=true aud_packets=1060 gamepad=true
[client-video] summary decoder_mode=HW_D3D11 vsync=true res=1920x1080 fps=60.16 mbps=20.77 rtt_ms=1.17 dec_ms=0.25 ren_ms=0.00 q=0 drop=0 loss_pct=0.00% aud_buf_ms=20.00 aud_underruns=1 audio=true aud_packets=1062 gamepad=true
[client] UDP RTT (20/20): min=0.06 ms | avg=0.09 ms | max=0.12 ms
[client] RESULT: received=32218 lost=0 loss_pct=0.000%
ffmpeg_remaining=0
```

Load-test 30 Mbps/10 s: intervalos 29.97 a 30.05 Mbps. No hay video en ese test. El benchmark de video no muestra panel (ren_ms=0).

## Repetir

Compilar cargo build --release. Ejecutar en terminales separadas PowerShell 5.1, desde la raiz, esperar tres segundos entre Host y Cliente. Usar solo credenciales ficticias; detener Host entre pruebas.

```powershell
# LAN Host
.\target\release\VikingoStream.exe --role host --bind 127.0.0.1:38800 --token local-bench-demo
# LAN Cliente
.\target\release\VikingoStream.exe --role client --host 127.0.0.1:38800 --token local-bench-demo --mode video --bench-secs 5 --fps 60 --bitrate 20
# Load-test, con el mismo Host LAN
.\target\release\VikingoStream.exe --role client --host 127.0.0.1:38800 --token local-bench-demo --mode load-test --mbps 30 --secs 10
# RELAY, en tres terminales
.\target\release\vikingo-rendezvous.exe --bind 127.0.0.1:38810
.\target\release\VikingoStream.exe --role host --bind 127.0.0.1:38800 --token local-bench-demo --vps 127.0.0.1:38810 --host-id bench-local
.\target\release\VikingoStream.exe --role client --host 127.0.0.1:38800 --token local-bench-demo --vps 127.0.0.1:38810 --host-id bench-local --force-relay --mode video --bench-secs 5 --fps 60 --bitrate 20
```

## Glass-to-glass

1. Abre [docs/stopwatch.html](docs/stopwatch.html) en el Host, inicia y pon pantalla completa.
2. Coloca Host y Cliente juntos en el encuadre de una camara a alturas similares. Registra modelos de panel, Hz, ajustes, versiones y transporte.
3. Toma al menos 10 fotos independientes por escenario, obturacion 1/500 s, o video 120/240 FPS. Conserva originales y descarta lecturas ambiguas documentando descartes.
4. Lee los tiempos y Frame # de ambos en cada foto. Calcula delta = T_host - T_cliente. Reporta minimo, promedio, p95 (rango ceil(0.95*n)) y maximo. Registra incertidumbre por frecuencia de panel/camara.
5. Repite con los mismos ajustes por producto y comparte muestras/fotos en la [plantilla](.github/ISSUE_TEMPLATE/benchmark_report.md).

P = Pendiente de medicion fotografica en hardware fisico.

| Escenario | VikingoStream | Moonlight+Sunshine | Parsec |
|---|---|---|---|
| LAN cable | P | P | P |
| Wi-Fi 5 GHz | P | P | P |
| 4G/5G / Internet | P | P | P |
| PC -> Android Host | P | Sin Host Android | Sin Host Android |

## Comparativa honesta

| Caracteristica | VikingoStream | Moonlight + Sunshine | Parsec |
|---|---|---|---|
| Licencia | MIT declarado en Cargo.toml; sin LICENSE raiz | GPL, abierto | Propietario |
| Latencia LAN medida en este estudio | Pendiente | Pendiente | Pendiente |
| Internet sin abrir puertos | P2P/relay propio | Depende de NAT/UPnP o solucion adicional | NAT traversal, relay segun oferta |
| Portabilidad | EXE; APK se instala | Segun plataforma | Segun plataforma |
| Multicliente cooperativo | Hasta 4 | Sesiones multiples configurables | Invitados en sesiones compatibles |
| Windows | Host/Cliente | Host/Cliente | Host/Cliente |
| Android Cliente / TV | Si/Si | Si/Si | Android; TV no confirmado |
| Android Host | Si | No | No |
| Linux | Servidores solamente | Host/Cliente | Cliente |
| macOS | Pendiente | Host/Cliente | Host/Cliente |
| iOS | Pendiente | Cliente | Sin cliente nativo confirmado |
| Firma comercial | No en Windows | Segun distribucion; sin verificar | Producto comercial; firma sin verificar |
| Auditoria externa | Ninguna | Sin verificar | Sin verificar |

Fuentes primarias: [Moonlight](https://moonlight-stream.org/), [Sunshine](https://docs.lizardbyte.dev/projects/sunshine/latest/), [Parsec](https://parsec.app/), [soporte Parsec](https://support.parsec.app/). No atribuimos cifras de auditorias ni usuarios sin evidencia.

### Donde nos ganan hoy Moonlight+Sunshine y Parsec

Moonlight+Sunshine cuenta con comunidad establecida y clientes/hosts multiplataforma maduros. Parsec tiene un producto comercial e infraestructura de conectividad madura. No hemos medido cual tiene menor latencia LAN en el mismo equipo; firma y cobertura de relay deben comprobarse por version/plan.

### Donde aporta VikingoStream

EXE Windows portable sin DLLs externas distribuidas, APK de unos 100 KB (99 562 bytes v2.7.3) sin Gradle, relay E2E propio auto-hospedable sin VPN ni abrir puertos del router del usuario y control PC <-> Android, incluido Host Android con teclado español, barra lateral y rotacion en vivo. Consulte [SECURITY.md](SECURITY.md).
