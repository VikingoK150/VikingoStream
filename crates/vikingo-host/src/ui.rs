use crate::ui_common::*;
use std::{net::Ipv4Addr, thread, time::Duration};
use vikingo_proto::settings::Ini;
use windows::Win32::{
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
    Networking::WinSock::{AF_INET, SOCKADDR_IN},
    UI::Input::KeyboardAndMouse::EnableWindow,
};

pub fn run() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let dir = folder()?;
    let path = dir.join("vikingo-host.ini");
    let mut ini = Ini::load(&path)?;
    let window = Window::new("VikingoStream Host", 680, 790)?;
    window.card("Red y Video", 20, 96, 640, 267);
    window.card("Audio y Control", 20, 377, 640, 205);
    let ips = local_ips();
    let ip_display = match ips.split_first() {
        Some((primary, others)) if !others.is_empty() => format!(
            "IP LAN: {primary}\r\nOtras: {}",
            others
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" / ")
        ),
        Some((primary, _)) => format!("IP LAN: {primary}"),
        None => "IP LAN: No detectada".into(),
    };
    window.accent_label(&ip_display, 44, 127, 474, 44)?;
    window.button("Copiar IP", 3, 531, 126, 90)?;
    let port = window.field("Puerto", ini.get("port", "38800"), 174)?;
    let token = window.field("Token LAN", ini.get("token", "vikingo-lan"), 210)?;
    let encoder = window.combo(
        "Encoder",
        &["auto".into(), "native".into(), "ffmpeg".into()],
        ["auto", "native", "ffmpeg"]
            .iter()
            .position(|item| *item == ini.get("encoder", "auto"))
            .unwrap_or(0),
        246,
    )?;
    let mut monitors = vec!["Monitor principal (automatico)".to_string()];
    monitors.extend(crate::video_native::monitor_names());
    let monitor = window.combo(
        "Monitor",
        &monitors,
        ini.get("monitor", "0").parse().unwrap_or(0),
        282,
    )?;
    let audio = window.checkbox("Audio", ini.get("audio", "true") == "true", 44, 415)?;
    let input = window.checkbox(
        "Teclado y Mouse",
        ini.get("input", "true") == "true",
        340,
        415,
    )?;
    let pad = window.checkbox(
        "Mando Xbox 360",
        ini.get("gamepad", "true") == "true",
        44,
        450,
    )?;
    let clipboard = window.checkbox(
        "Portapapeles",
        ini.get("clipboard", "true") == "true",
        340,
        450,
    )?;
    let mut mic_outputs = vec!["Desactivado".into()];
    mic_outputs.extend(crate::mic::endpoint_names(false));
    let mic_index = mic_outputs
        .iter()
        .position(|name| name == ini.get("mic_output", ""))
        .unwrap_or(0);
    let mic_output = window.combo("Salida Microfono", &mic_outputs, mic_index, 487)?;
    let vigem = window.label("", 44, 533, 300, 28)?;
    let install = window.button("Instalar ViGEmBus", 2, 405, 525, 215)?;
    let start = window.button("Iniciar Host", 1, 20, 598, 640)?;
    let status = window.status(654, 120)?;
    let mut running: Option<Session> = None;
    let mut closing = false;
    let mut last_check = std::time::Instant::now() - Duration::from_secs(2);
    window.show(true);
    loop {
        if last_check.elapsed() >= Duration::from_secs(2) {
            let ready = vigem_client::Client::connect().is_ok();
            window.badge(if running.is_some() {
                "EN LINEA"
            } else if ready {
                "ViGEmBus OK"
            } else {
                "Falta ViGEmBus"
            });
            set_text(
                vigem,
                if ready {
                    "ViGEmBus: Listo"
                } else {
                    "ViGEmBus: No instalado"
                },
            );
            unsafe {
                let _ = EnableWindow(install, !ready);
            }
            last_check = std::time::Instant::now();
        }
        for event in window.pump() {
            match event {
                CLOSE => {
                    closing = true;
                    if let Some(session) = running.as_mut() {
                        session.request_stop();
                    } else {
                        return Ok(());
                    }
                }
                1 if running.is_some() => {
                    running.as_mut().unwrap().request_stop();
                    set_text(start, "Deteniendo...");
                }
                1 => {
                    let port_text = text(port);
                    let token_text = text(token);
                    let encoder_text =
                        ["auto", "native", "ffmpeg"][combo_index(encoder).min(2)].to_string();
                    if port_text
                        .parse::<u16>()
                        .ok()
                        .filter(|port| *port > 0)
                        .is_none()
                        || token_text.is_empty()
                        || !matches!(encoder_text.as_str(), "auto" | "native" | "ffmpeg")
                    {
                        window
                            .alert("Puerto, token o encoder no válidos (auto / native / ffmpeg).");
                        continue;
                    }
                    for (key, value) in [
                        ("port", port_text.as_str()),
                        ("token", token_text.as_str()),
                        ("encoder", encoder_text.as_str()),
                    ] {
                        ini.set(key, value);
                    }
                    for (key, control) in [("audio", audio), ("input", input), ("gamepad", pad)] {
                        ini.set(key, if checked(control) { "true" } else { "false" });
                    }
                    let monitor_index = combo_index(monitor);
                    let mic_index = combo_index(mic_output);
                    ini.set("monitor", &monitor_index.to_string());
                    ini.set(
                        "mic_output",
                        mic_outputs.get(mic_index).map(String::as_str).unwrap_or(""),
                    );
                    ini.set(
                        "clipboard",
                        if checked(clipboard) { "true" } else { "false" },
                    );
                    if let Err(e) = ini.save(&path) {
                        window.alert(&e.to_string());
                        continue;
                    }
                    let mut args = vec![
                        "--bind".into(),
                        format!("0.0.0.0:{port_text}"),
                        "--token".into(),
                        token_text,
                        "--encoder".into(),
                        encoder_text,
                        "--ui-stop-stdin".into(),
                    ];
                    for (flag, control) in [
                        ("--no-audio", audio),
                        ("--no-input", input),
                        ("--no-gamepad", pad),
                    ] {
                        if !checked(control) {
                            args.push(flag.into());
                        }
                    }
                    if monitor_index > 0 {
                        args.extend(["--monitor".into(), (monitor_index - 1).to_string()]);
                    }
                    if mic_index > 0 {
                        args.extend(["--mic-output-device".into(), mic_outputs[mic_index].clone()]);
                    }
                    if !checked(clipboard) {
                        args.push("--no-clipboard".into());
                    }
                    match Session::spawn(&args) {
                        Ok(session) => {
                            running = Some(session);
                            set_text(start, "Detener Host");
                            set_text(status, "Iniciando servidor...");
                        }
                        Err(e) => window.alert(&e.to_string()),
                    }
                }
                3 => {
                    if let Some(ip) = ips.first() {
                        if crate::clipboard::copy_text(window.hwnd, &ip.to_string()) {
                            window.alert("IP copiada al portapapeles.");
                        } else {
                            window.alert("No se pudo copiar la IP.");
                        }
                    } else {
                        window.alert("No hay una IP LAN detectada.");
                    }
                }
                2 => {
                    install_vigem(&window, &dir);
                    last_check = std::time::Instant::now() - Duration::from_secs(2);
                }
                _ => {}
            }
        }
        if let Some(session) = running.as_mut() {
            if session.drain() {
                set_text(status, &session.lines.join("\r\n"));
            }
            if let Some(exit) = session.child.try_wait()? {
                session.drain();
                set_text(
                    status,
                    &format!("{}\r\nHost detenido ({exit}).", session.lines.join("\r\n")),
                );
                if !exit.success() && !closing {
                    window.alert(&session.lines.join("\r\n"));
                }
                running = None;
                set_text(start, "Iniciar Host");
                if closing {
                    return Ok(());
                }
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn install_vigem(window: &Window, dir: &std::path::Path) {
    use windows::{
        core::{w, PCWSTR},
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };
    let installer = dir.join("ViGEmBus_Setup.exe");
    if !installer.is_file() {
        window.alert("No se encontró ViGEmBus_Setup.exe. Descarga oficial: https://github.com/nefarius/ViGEmBus/releases");
        return;
    }
    let installer = wide(&installer.to_string_lossy());
    unsafe {
        let result = ShellExecuteW(
            Some(window.hwnd),
            w!("open"),
            PCWSTR(installer.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
        if result.0 as usize <= 32 {
            window.alert(&format!(
                "No se pudo ejecutar el instalador (código {}).",
                result.0 as usize
            ));
        }
    }
}

fn local_ips() -> Vec<Ipv4Addr> {
    unsafe {
        let mut size = 0u32;
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let _ = GetAdaptersAddresses(AF_INET.0 as u32, flags, None, None, &mut size);
        if size == 0 {
            return Vec::new();
        }
        let mut storage = vec![0usize; (size as usize).div_ceil(std::mem::size_of::<usize>())];
        let mut adapter = storage.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        if GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(adapter), &mut size) != 0 {
            return Vec::new();
        }
        let mut result = Vec::new();
        while !adapter.is_null() {
            let a = &*adapter;
            if a.OperStatus == IfOperStatusUp {
                let mut address = a.FirstUnicastAddress;
                while !address.is_null() {
                    let unicast = &*address;
                    let raw = unicast.Address.lpSockaddr;
                    if !raw.is_null() && (*raw).sa_family == AF_INET {
                        let ip = Ipv4Addr::from(
                            (*raw.cast::<SOCKADDR_IN>())
                                .sin_addr
                                .S_un
                                .S_addr
                                .to_ne_bytes(),
                        );
                        if !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() {
                            result.push(ip);
                        }
                    }
                    address = unicast.Next;
                }
            }
            adapter = a.Next;
        }
        result.sort_by_key(|ip| (!ip.is_private(), ip.octets()));
        result.dedup();
        result
    }
}
