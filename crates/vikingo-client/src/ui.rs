use crate::ui_common::*;
use std::{net::Ipv4Addr, thread, time::Duration};
use vikingo_proto::settings::Ini;

pub fn run() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let path = folder()?.join("vikingo-client.ini");
    let mut ini = Ini::load(&path)?;
    let window = Window::new("VikingoStream", 680, 853)?;
    window.card("Conexion y Calidad", 20, 96, 640, 344);
    window.card("Experiencia y Perifericos", 20, 454, 640, 292);
    let host = window.field("IP del Host", ini.get("host", "192.168.0.150"), 135)?;
    let port = window.field("Puerto", ini.get("port", "38800"), 171)?;
    let token = window.field("Token LAN", ini.get("token", "vikingo-lan"), 207)?;
    let fps = window.field("FPS", ini.get("fps", "60"), 243)?;
    let bitrate = window.field("Bitrate Mbps", ini.get("bitrate", "35"), 279)?;
    let vps = window.field("Servidor VPS (opcional)", ini.get("vps", ""), 315)?;
    let host_id = window.field("ID del Host", ini.get("host_id", ""), 351)?;
    let vps_secret = window.field("Secreto VPS", ini.get("vps_secret", ""), 387)?;
    let vsync = window.checkbox(
        "VSync (sin tirones)",
        ini.get("vsync", "true") == "true",
        44,
        492,
    )?;
    let audio = window.checkbox("Audio", ini.get("audio", "true") == "true", 340, 492)?;
    let input = window.checkbox(
        "Teclado y Mouse",
        ini.get("input", "true") == "true",
        44,
        525,
    )?;
    let pad = window.checkbox(
        "Mando Bluetooth/USB",
        ini.get("gamepad", "true") == "true",
        340,
        525,
    )?;
    let clipboard = window.checkbox(
        "Portapapeles",
        ini.get("clipboard", "true") == "true",
        44,
        558,
    )?;
    let immersion = window.checkbox(
        "Modo Inmersion",
        ini.get("immersion", "false") == "true",
        340,
        558,
    )?;
    let mic = window.checkbox(
        "Microfono remoto",
        ini.get("mic", "false") == "true",
        44,
        591,
    )?;
    let adaptive = window.checkbox(
        "Bitrate adaptativo",
        ini.get("adaptive", "false") == "true",
        340,
        591,
    )?;
    let minimum = window.field("Bitrate minimo (Mbps)", ini.get("min_bitrate", "20"), 631)?;
    let mut microphones = vec!["Predeterminado".into()];
    microphones.extend(crate::mic::endpoint_names(true));
    let mic_index = microphones
        .iter()
        .position(|name| name == ini.get("mic_device", ""))
        .unwrap_or(0);
    let mic_device = window.combo("Microfono", &microphones, mic_index, 667)?;
    window.button("Conectar", 1, 20, 760, 450)?;
    window.button("Ver atajos", 2, 486, 760, 174)?;
    window.label("Shift+F1: ayuda rápida durante la sesión", 24, 819, 632, 26)?;
    window.show(true);
    let mut running: Option<Session> = None;
    loop {
        for event in window.pump() {
            match event {
                CLOSE if running.is_none() => return Ok(()),
                2 => window.alert(SHORTCUTS),
                1 if running.is_none() => {
                    let host_value = text(host);
                    let port_value = text(port);
                    let token_value = text(token);
                    let fps_value = text(fps);
                    let bitrate_value = text(bitrate);
                    let vps_value = text(vps);
                    let id_value = text(host_id);
                    let secret_value = text(vps_secret);
                    if (!vps_value.is_empty() && id_value.is_empty())
                        || (vps_value.is_empty() && host_value.parse::<Ipv4Addr>().is_err())
                        || port_value.parse::<u16>().ok().filter(|p| *p > 0).is_none()
                        || token_value.is_empty()
                        || fps_value.parse::<u8>().ok().filter(|p| *p > 0).is_none()
                        || bitrate_value
                            .parse::<u8>()
                            .ok()
                            .filter(|p| *p > 0)
                            .is_none()
                    {
                        window.alert("IP, puerto, token, FPS o bitrate no validos.");
                        continue;
                    }
                    for (key, value) in [
                        ("vps", vps_value.as_str()),
                        ("host_id", id_value.as_str()),
                        ("vps_secret", secret_value.as_str()),
                        ("host", host_value.as_str()),
                        ("port", port_value.as_str()),
                        ("token", token_value.as_str()),
                        ("fps", fps_value.as_str()),
                        ("bitrate", bitrate_value.as_str()),
                    ] {
                        ini.set(key, value);
                    }
                    for (key, control) in [
                        ("vsync", vsync),
                        ("audio", audio),
                        ("input", input),
                        ("gamepad", pad),
                    ] {
                        ini.set(key, if checked(control) { "true" } else { "false" });
                    }
                    let minimum_value = text(minimum);
                    if checked(adaptive)
                        && minimum_value
                            .parse::<u8>()
                            .ok()
                            .filter(|value| {
                                *value > 0 && *value <= bitrate_value.parse::<u8>().unwrap()
                            })
                            .is_none()
                    {
                        window.alert(
                            "El bitrate minimo debe ser positivo y no superar el bitrate inicial.",
                        );
                        continue;
                    }
                    let mic_index = combo_index(mic_device);
                    for (key, control) in [
                        ("clipboard", clipboard),
                        ("immersion", immersion),
                        ("adaptive", adaptive),
                        ("mic", mic),
                    ] {
                        ini.set(key, if checked(control) { "true" } else { "false" });
                    }
                    ini.set("min_bitrate", &minimum_value);
                    ini.set(
                        "mic_device",
                        microphones.get(mic_index).map(String::as_str).unwrap_or(""),
                    );
                    if let Err(e) = ini.save(&path) {
                        window.alert(&e.to_string());
                        continue;
                    }
                    let mut args = vec![
                        "--host".into(),
                        format!("{host_value}:{port_value}"),
                        "--token".into(),
                        token_value,
                        "--mode".into(),
                        "video".into(),
                        "--fps".into(),
                        fps_value,
                        "--bitrate".into(),
                        bitrate_value,
                    ];
                    if !vps_value.is_empty() {
                        args.extend([
                            "--vps".into(),
                            vps_value,
                            "--host-id".into(),
                            id_value,
                            "--vps-secret".into(),
                            secret_value,
                        ]);
                    }
                    for (flag, control) in [
                        ("--no-vsync", vsync),
                        ("--no-audio", audio),
                        ("--no-input", input),
                        ("--no-gamepad", pad),
                    ] {
                        if !checked(control) {
                            args.push(flag.into());
                        }
                    }
                    if !checked(clipboard) {
                        args.push("--no-clipboard".into());
                    }
                    if checked(immersion) {
                        args.push("--immersion".into());
                    }
                    if checked(adaptive) {
                        args.extend([
                            "--adaptive-bitrate".into(),
                            "--min-bitrate".into(),
                            minimum_value,
                        ]);
                    }
                    if checked(mic) {
                        args.push("--mic".into());
                        if mic_index > 0 {
                            args.extend(["--mic-device".into(), microphones[mic_index].clone()]);
                        }
                    }
                    match Session::spawn(&args) {
                        Ok(session) => {
                            running = Some(session);
                            window.badge("EN LINEA");
                            window.show(false);
                        }
                        Err(e) => window.alert(&e.to_string()),
                    }
                }
                _ => {}
            }
        }
        if let Some(session) = running.as_mut() {
            session.drain();
            if let Some(exit) = session.child.try_wait()? {
                thread::sleep(Duration::from_millis(30));
                session.drain();
                window.badge("LISTO");
                window.show(true);
                if !exit.success() {
                    window.alert(&format!("{exit}\r\n{}", session.lines.join("\r\n")));
                }
                running = None;
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
}
