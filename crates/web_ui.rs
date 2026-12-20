#[path = "cloud_ui.rs"]
mod cloud_ui;
#[path = "windows_product.rs"]
mod windows_product;
use crate::ui_common::{folder, local_ips, Session};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::{
        run_return::EventLoopExtRunReturn,
        windows::{EventLoopBuilderExtWindows, WindowExtWindows},
    },
    window::{Theme, WindowBuilder},
};
use vikingo_proto::{profile::ConnectionProfile, settings::Ini};
use windows::{
    core::{w, PCWSTR, PWSTR},
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE},
        UI::{
            Controls::Dialogs::*,
            Shell::ShellExecuteW,
            WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK, SW_SHOWNORMAL},
        },
    },
};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder};

#[derive(Serialize, Deserialize)]
struct Profiles {
    profiles: Vec<ConnectionProfile>,
    selected: usize,
}
impl Profiles {
    fn load(dir: &Path) -> io::Result<Self> {
        let path = dir.join("vikingo-profiles.ini");
        match fs::read(&path) {
            Ok(bytes) => {
                let mut data: Self = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
                data.selected = data.selected.min(data.profiles.len().saturating_sub(1));
                Ok(data)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self {
                profiles: vec![profile_from_ini(
                    &Ini::load(&dir.join("vikingo-client.ini"))?,
                    false,
                )],
                selected: 0,
            }),
            Err(e) => Err(e),
        }
    }
    fn save(&self, dir: &Path) -> io::Result<()> {
        fs::write(
            dir.join("vikingo-profiles.ini"),
            serde_json::to_vec_pretty(self).map_err(io::Error::other)?,
        )
    }
    fn add(&mut self, mut profile: ConnectionProfile, dir: &Path) -> io::Result<()> {
        let base = profile.name.clone();
        let mut suffix = 2;
        while self.profiles.iter().any(|p| p.name == profile.name) {
            profile.name = format!("{base} ({suffix})");
            suffix += 1;
        }
        self.profiles.push(profile);
        self.selected = self.profiles.len() - 1;
        self.save(dir)
    }
}
struct HostConfig {
    profile: ConnectionProfile,
    monitor: usize,
    audio_pid: u32,
    encoder: String,
    mic_output: String,
}
fn profile_from_ini(ini: &Ini, host: bool) -> ConnectionProfile {
    let current = ConnectionProfile::default();
    let flag =
        |key: &str, default: bool| ini.get(key, if default { "true" } else { "false" }) == "true";
    ConnectionProfile {
        name: ini
            .get("name", if host { "Mi PC Casa" } else { "Mi PC" })
            .into(),
        lan_ip: if host {
            local_ips()
                .first()
                .copied()
                .unwrap_or(std::net::Ipv4Addr::LOCALHOST)
                .to_string()
        } else {
            ini.get("host", &current.lan_ip).into()
        },
        lan_port: ini.get("port", "38800").parse().unwrap_or(38800),
        vps: ini.get("vps", "").into(),
        host_id: ini.get("host_id", "").into(),
        vps_secret: ini.get("vps_secret", "").into(),
        token: ini.get("token", &current.token).into(),
        resolution: ini.get("resolution", "1080p").into(),
        codec: ini.get("codec", "h264").into(),
        fps: ini.get("fps", "60").parse().unwrap_or(60),
        bitrate: ini.get("bitrate", "35").parse().unwrap_or(35),
        vsync: flag("vsync", true),
        audio: flag("audio", true),
        input: flag("input", true),
        gamepad: flag("gamepad", true),
        clipboard: flag("clipboard", true),
        immersion: flag("immersion", false),
        adaptive: flag("adaptive", false),
        min_bitrate: ini.get("min_bitrate", "20").parse().unwrap_or(20),
        mic: flag("mic", false),
        mic_device: ini.get("mic_device", "").into(),
    }
}
fn generated_id() -> String {
    format!("pc-{:08x}", OsRng.next_u32())
}
fn secure_token() -> String {
    let mut bytes = [0; 32];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
impl HostConfig {
    fn load(dir: &Path) -> io::Result<Self> {
        let ini = Ini::load(&dir.join("vikingo-host.ini"))?;
        let mut profile = profile_from_ini(&ini, true);
        let generated = profile.host_id.trim().is_empty();
        if generated {
            profile.host_id = generated_id();
        }
        let config = Self {
            profile,
            monitor: ini.get("monitor", "0").parse().unwrap_or(0),
            audio_pid: 0,
            encoder: ini.get("encoder", "auto").into(),
            mic_output: ini.get("mic_output", "").into(),
        };
        if generated {
            config.save(dir)?;
        }
        Ok(config)
    }
    fn save(&self, dir: &Path) -> io::Result<()> {
        let path = dir.join("vikingo-host.ini");
        let mut ini = Ini::load(&path)?;
        let p = &self.profile;
        for (key, value) in [
            ("name", p.name.as_str()),
            ("token", &p.token),
            ("vps", &p.vps),
            ("host_id", &p.host_id),
            ("vps_secret", &p.vps_secret),
            ("encoder", &self.encoder),
            ("mic_output", &self.mic_output),
        ] {
            ini.set(key, value)
        }
        ini.set("port", &p.lan_port.to_string());
        ini.set("monitor", &self.monitor.to_string());
        for (key, value) in [
            ("audio", p.audio),
            ("input", p.input),
            ("gamepad", p.gamepad),
            ("clipboard", p.clipboard),
        ] {
            ini.set(key, if value { "true" } else { "false" });
        }
        ini.save(&path)
    }
}
fn args_for(p: &ConnectionProfile, host: Option<&HostConfig>) -> Vec<String> {
    let mut args = if let Some(config) = host {
        let mut a = vec![
            "--bind".into(),
            format!("0.0.0.0:{}", p.lan_port),
            "--encoder".into(),
            config.encoder.clone(),
            "--ui-stop-stdin".into(),
        ];
        if config.audio_pid > 0 {
            a.extend(["--audio-pid".into(), config.audio_pid.to_string()]);
        }
        if config.monitor > 0 {
            a.extend(["--monitor".into(), (config.monitor - 1).to_string()]);
        }
        if !config.mic_output.is_empty() && config.mic_output != "Desactivado" {
            a.extend(["--mic-output-device".into(), config.mic_output.clone()]);
        }
        a
    } else {
        let mut a = vec![
            "--host".into(),
            format!("{}:{}", p.lan_ip, p.lan_port),
            "--mode".into(),
            "video".into(),
            "--resolution".into(),
            p.resolution.clone(),
            "--codec".into(),
            p.codec.clone(),
            "--fps".into(),
            p.fps.to_string(),
            "--bitrate".into(),
            p.bitrate.to_string(),
        ];
        if !p.vsync {
            a.push("--no-vsync".into())
        }
        if p.immersion {
            a.push("--immersion".into())
        }
        if p.adaptive {
            a.extend([
                "--adaptive-bitrate".into(),
                "--min-bitrate".into(),
                p.min_bitrate.to_string(),
            ])
        }
        if p.mic {
            a.push("--mic".into());
            if !p.mic_device.is_empty() && p.mic_device != "Predeterminado" {
                a.extend(["--mic-device".into(), p.mic_device.clone()])
            }
        }
        a
    };
    args.splice(
        0..0,
        [
            "--role".into(),
            if host.is_some() {
                "host".into()
            } else {
                "client".into()
            },
        ],
    );
    args.extend(["--token".into(), p.token.clone()]);
    for (flag, enabled) in [
        ("--no-audio", p.audio),
        ("--no-input", p.input),
        ("--no-gamepad", p.gamepad),
        ("--no-clipboard", p.clipboard),
    ] {
        if !enabled {
            args.push(flag.into())
        }
    }
    if !p.vps.is_empty() {
        args.extend([
            "--vps".into(),
            p.vps.clone(),
            "--host-id".into(),
            p.host_id.clone(),
            "--vps-secret".into(),
            p.vps_secret.clone(),
        ]);
    }
    args
}

fn file_dialog(owner: HWND, save: bool, name: &str, directory: &Path) -> Option<PathBuf> {
    unsafe {
        let mut buffer = vec![0u16; 32768];
        if save {
            let safe: String = name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            let suggested = directory.join(format!(
                "{}.vikingo",
                if safe.is_empty() { "perfil" } else { &safe }
            ));
            let suggested = suggested.to_string_lossy();
            for (dest, src) in buffer.iter_mut().zip(suggested.encode_utf16()) {
                *dest = src;
            }
        }
        let filter: Vec<u16> = "Perfil VikingoStream (*.vikingo)\0*.vikingo\0\0"
            .encode_utf16()
            .collect();
        let initial_dir = crate::ui_common::wide(&directory.to_string_lossy());
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(buffer.as_mut_ptr()),
            nMaxFile: buffer.len() as u32,
            lpstrDefExt: w!("vikingo"),
            lpstrInitialDir: PCWSTR(initial_dir.as_ptr()),
            Flags: OFN_EXPLORER
                | OFN_NOCHANGEDIR
                | OFN_PATHMUSTEXIST
                | if save {
                    OFN_OVERWRITEPROMPT
                } else {
                    OFN_FILEMUSTEXIST
                },
            ..Default::default()
        };
        let ok = if save {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        };
        if !ok.as_bool() {
            return None;
        }
        let end = buffer
            .iter()
            .position(|ch| *ch == 0)
            .unwrap_or(buffer.len());
        Some(PathBuf::from(String::from_utf16_lossy(&buffer[..end])))
    }
}
fn emit(view: &WebView, value: Value) {
    if let Ok(payload) = serde_json::to_string(&value) {
        let _ = view.evaluate_script(&format!("window.receive({payload});"));
    }
}
fn notify(view: &WebView, kind: &str, text: &str) {
    emit(view, json!({"kind":kind,"text":text}));
}
#[derive(Deserialize)]
struct Request {
    action: String,
    #[serde(default)]
    id: u32,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    input: bool,
    #[serde(default)]
    gamepad: bool,
    role: Option<Role>,
    #[serde(default)]
    profile: Option<ConnectionProfile>,
    #[serde(default)]
    index: usize,
    #[serde(default)]
    link: String,
    #[serde(default)]
    monitor: usize,
    #[serde(default)]
    audio_pid: u32,
    #[serde(default)]
    encoder: String,
    #[serde(default)]
    mic_output: String,
    #[serde(default)]
    cloud: Value,
}
#[derive(Debug, PartialEq, Eq)]
struct HostStatus {
    label: &'static str,
    tone: &'static str,
    vps_error: Option<String>,
}

// Events are read newest first. Ordinary streaming telemetry must not alter
// the last known registration state.
fn evaluate_host_status(lines: &[String]) -> Option<HostStatus> {
    for line in lines
        .iter()
        .rev()
        .filter(|line| line.starts_with("[host-vps]"))
    {
        if line.contains("registered host_id=") || line.contains("transport=") {
            return Some(HostStatus {
                label: "EN LÍNEA · VPS",
                tone: "online",
                vps_error: None,
            });
        }
        let lower = line.to_lowercase();
        if lower.contains("no responde")
            || lower.contains("incorrecto")
            || lower.contains("no se pudo")
            || lower.contains("inválido")
        {
            return Some(HostStatus {
                label: "VPS SIN RESPUESTA",
                tone: "warn",
                vps_error: Some(line.clone()),
            });
        }
    }
    lines
        .iter()
        .any(|line| line.contains("listening on"))
        .then_some(HostStatus {
            label: "EN LÍNEA · LAN",
            tone: "online",
            vps_error: None,
        })
}

#[cfg(test)]
mod host_status_tests {
    use super::*;
    #[test]
    fn vps_recovers_and_clears_error() {
        let lines = vec![
            "[host-vps] El VPS no responde.".into(),
            "[host-vps] registered host_id=pc public=127.0.0.1:38810".into(),
        ];
        assert_eq!(
            evaluate_host_status(&lines),
            Some(HostStatus {
                label: "EN LÍNEA · VPS",
                tone: "online",
                vps_error: None
            })
        );
    }
    #[test]
    fn vps_timeout_overrides_old_registration() {
        let error = "[host-vps] El VPS no responde.".to_string();
        let lines = vec![
            "[host-vps] registered host_id=pc public=127.0.0.1:38810".into(),
            error.clone(),
            "[host-video] fps=60".into(),
        ];
        assert_eq!(
            evaluate_host_status(&lines),
            Some(HostStatus {
                label: "VPS SIN RESPUESTA",
                tone: "warn",
                vps_error: Some(error)
            })
        );
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Role {
    Welcome,
    Host,
    Client,
}
fn change_role(current: Role, next: Role, running: bool) -> Result<Role, String> {
    if current != next && running {
        Err("Deten la sesion activa antes de cambiar de modo.".into())
    } else {
        Ok(next)
    }
}
struct Launcher {
    role: Role,
    mic_inputs: Vec<String>,
    mic_outputs: Vec<String>,
    dir: PathBuf,
    host: Option<HostConfig>,
    profiles: Option<Profiles>,
    monitors: Vec<String>,
    ips: Vec<String>,
    vigem: Option<fn() -> bool>,
    running: Option<Session>,
    closing: bool,
    restart_host: bool,
    last_check: Instant,
    vigem_ready: bool,
    tone: &'static str,
    last_vps_error: Option<String>,
    status: String,
    logs: String,
    generated_link: String,
    cloud: cloud_ui::CloudUi,
    updates: Option<std::sync::mpsc::Receiver<Option<(String, String)>>>,
    release_url: Option<String>,
    minimize_to_tray: bool,
    client_snapshot: Option<Value>,
}
impl Launcher {
    fn state(&self) -> Value {
        let common = json!({"role":self.role,"monitors":self.monitors,"microphones":if self.role == Role::Host { &self.mic_outputs } else { &self.mic_inputs },"ips":self.ips,
            "running":self.running.is_some(),"status":self.status,"tone":self.tone,"vigem":self.vigem_ready,"logs":self.logs,"cloud":self.cloud.state()});
        let mut data = common;
        data["minimize_to_tray"] = json!(self.minimize_to_tray);
        data["startup"] = json!(windows_product::startup_enabled());
        data["associated"] = json!(windows_product::associated());
        data["quality_presets"]=json!(vikingo_proto::profile::quality_presets().map(|(name,profile)|json!({"name":name,"resolution":profile.resolution,"codec":profile.codec,"fps":profile.fps,"bitrate":profile.bitrate,"adaptive":profile.adaptive,"min_bitrate":profile.min_bitrate})));
        if let Some(host) = &self.host {
            data["profile"] = json!(host.profile);
            data["monitor"] = json!(host.monitor);
            data["audio_pid"] = json!(host.audio_pid);
            data["audio_apps"] = json!(vikingo_host::audio_applications());
            data["encoder"] = json!(host.encoder);
            data["mic_output"] = json!(host.mic_output);
        }
        if let Some(profiles) = &self.profiles {
            data["profiles"] = json!(profiles.profiles);
            data["selected"] = json!(profiles.selected);
        }
        data
    }
    fn emit_state(&self, view: &WebView, kind: &str) {
        emit(view, json!({"kind":kind,"data":self.state()}));
    }
    fn emit_status(&self, view: &WebView) {
        emit(
            view,
            json!({"kind":"status","data":{"running":self.running.is_some(),"status":self.status,"tone":self.tone,"vigem":self.vigem_ready,"logs":self.logs}}),
        );
    }
    fn save_host(&mut self, request: &Request) -> Result<(), String> {
        let mut p = request
            .profile
            .clone()
            .ok_or("Falta configuración del host.")?;
        if p.host_id.trim().is_empty() {
            p.host_id = generated_id()
        }
        // The exported address is the actual LAN interface of this host.
        p.lan_ip = self.ips.first().cloned().unwrap_or("127.0.0.1".into());
        p = p.validated()?;
        if !matches!(request.encoder.as_str(), "auto" | "native" | "ffmpeg") {
            return Err("Encoder inválido.".into());
        }
        let config = HostConfig {
            profile: p,
            monitor: request.monitor.min(self.monitors.len().saturating_sub(1)),
            audio_pid: request.audio_pid,
            encoder: request.encoder.clone(),
            mic_output: request.mic_output.clone(),
        };
        config.save(&self.dir).map_err(|e| e.to_string())?;
        if let Some(old) = &self.host {
            if old.profile.host_id != config.profile.host_id {
                self.cloud.delete_host(&old.profile.host_id);
            }
        }
        self.host = Some(config);
        self.cloud.sync_needed = true;
        Ok(())
    }
    fn save_client(&mut self, p: ConnectionProfile) -> Result<(), String> {
        let p = p.validated()?;
        let profiles = self.profiles.as_mut().ok_or("No hay lista de perfiles.")?;
        let slot = profiles
            .profiles
            .get_mut(profiles.selected)
            .ok_or("Selecciona un perfil.")?;
        *slot = p;
        profiles.save(&self.dir).map_err(|e| e.to_string())
    }
    fn share_profile(&self) -> Result<ConnectionProfile, String> {
        self.host
            .as_ref()
            .map(|h| h.profile.clone())
            .ok_or("Perfil del host no disponible.".into())
    }
    fn emit_cloud(&self, view: &WebView) {
        emit(view, json!({"kind":"cloud","data":self.cloud.state()}));
    }
    fn connect_cloud(
        &mut self,
        profile: ConnectionProfile,
        save: bool,
        view: &WebView,
        window: &tao::window::Window,
    ) -> Result<(), String> {
        if self.role != Role::Client || self.running.is_some() {
            return Err("Ya hay una sesión activa.".into());
        }
        let profile = profile.validated()?;
        if save {
            self.profiles
                .as_mut()
                .ok_or("No hay perfiles.")?
                .add(profile.clone(), &self.dir)
                .map_err(|e| e.to_string())?;
            self.emit_state(view, "state");
        }
        self.running = Some(Session::spawn(&args_for(&profile, None)).map_err(|e| e.to_string())?);
        self.status = "INICIANDO".into();
        self.tone = "idle";
        self.logs.clear();
        notify(view, "error", "");
        self.emit_status(view);
        window.set_visible(false);
        Ok(())
    }
    fn request(
        &mut self,
        request: Request,
        view: &WebView,
        window: &tao::window::Window,
        owner: HWND,
    ) -> Result<(), String> {
        let action = request.action.as_str();
        if action == "set_role" {
            let next = change_role(
                self.role,
                request.role.ok_or("Modo invalido.")?,
                self.running.is_some(),
            )?;
            if next != self.role {
                self.role = next;
                self.status = if next == Role::Host {
                    "DETENIDO"
                } else {
                    "LISTO"
                }
                .into();
                self.tone = "idle";
                self.logs.clear();
                self.cloud.switch_role(next == Role::Host);
                self.emit_state(view, "state");
            }
            return Ok(());
        }
        let host_only = matches!(
            action,
            "generate_key"
                | "export"
                | "copy_link"
                | "qr"
                | "copy_ip"
                | "start"
                | "stop"
                | "install"
                | "cloud_code"
                | "cloud_revoke"
                | "cloud_decision"
        );
        let client_only = matches!(
            action,
            "new"
                | "select"
                | "delete"
                | "import_file"
                | "import_link"
                | "connect"
                | "cloud_connect"
                | "cloud_join"
                | "cloud_delete_host"
        );
        if (host_only && self.role != Role::Host)
            || (client_only && self.role != Role::Client)
            || (self.role == Role::Welcome && action != "ready")
        {
            return Err("Accion no disponible en este modo.".into());
        }
        match action {
            "ready" => self.emit_state(view, "state"),
            "cloud_connect" => {
                let profile = self
                    .cloud
                    .profile(request.index, request.cloud["host_id"].as_str())?;
                self.connect_cloud(profile, false, view, window)?;
            }
            "cloud_copy" => {
                let code = request.cloud["code"].as_str().ok_or("Código inválido.")?;
                if !crate::clipboard::copy_text(owner, code) {
                    return Err("No se pudo copiar el código.".into());
                }
                notify(view, "notice", "¡Código copiado!");
            }
            action if action.starts_with("cloud_") => {
                let host_id = self
                    .host
                    .as_ref()
                    .filter(|_| self.role == Role::Host)
                    .map(|host| host.profile.host_id.as_str());
                self.cloud.action(action, &request.cloud, host_id)?;
                self.emit_cloud(view);
            }
            "save" => {
                if self.running.is_some() {
                    return Err("Detén la sesión antes de modificar la configuración.".into());
                }
                if self.role == Role::Host {
                    self.save_host(&request)?
                } else {
                    self.save_client(request.profile.ok_or("Perfil vacío.")?)?;
                }
                self.emit_state(view, "state");
                notify(view, "notice", "Configuración guardada.");
            }
            "generate_key" => {
                if self.role != Role::Host || self.running.is_some() {
                    return Err("Detén el host antes de renovar la clave.".into());
                }
                let mut request = request;
                let mut profile = request.profile.take().ok_or("Falta el perfil del host.")?;
                profile.token = secure_token();
                request.profile = Some(profile);
                self.save_host(&request)?;
                self.emit_state(view, "state");
                notify(view, "notice", "Clave segura generada.");
            }
            "new" => {
                let profiles = self
                    .profiles
                    .as_mut()
                    .ok_or("Acción exclusiva del cliente.")?;
                profiles
                    .add(
                        ConnectionProfile {
                            name: "Nueva PC".into(),
                            ..Default::default()
                        },
                        &self.dir,
                    )
                    .map_err(|e| e.to_string())?;
                self.emit_state(view, "new");
            }
            "select" => {
                let profiles = self.profiles.as_mut().ok_or("No hay perfiles.")?;
                if request.index >= profiles.profiles.len() {
                    return Err("Perfil no disponible.".into());
                }
                profiles.selected = request.index;
                profiles.save(&self.dir).map_err(|e| e.to_string())?;
                self.emit_state(view, "state");
            }
            "delete" => {
                let profiles = self.profiles.as_mut().ok_or("No hay perfiles.")?;
                if request.index >= profiles.profiles.len() {
                    return Err("Perfil no disponible.".into());
                }
                profiles.profiles.remove(request.index);
                profiles.selected = profiles
                    .selected
                    .min(profiles.profiles.len().saturating_sub(1));
                profiles.save(&self.dir).map_err(|e| e.to_string())?;
                self.emit_state(view, "state");
                notify(view, "notice", "Equipo local eliminado.");
            }
            "import_file" | "import_link" => {
                let p = if request.action == "import_file" {
                    let Some(path) = file_dialog(owner, false, "", &self.dir) else {
                        return Ok(());
                    };
                    ConnectionProfile::from_file(&path).map_err(|e| e.to_string())?
                } else {
                    ConnectionProfile::from_link(&request.link)?
                };
                self.profiles
                    .as_mut()
                    .ok_or("Acción exclusiva del cliente.")?
                    .add(p, &self.dir)
                    .map_err(|e| e.to_string())?;
                self.emit_state(view, "state");
                notify(view, "notice", "Perfil importado.");
            }
            "export" | "copy_link" | "qr" => {
                let p = self.share_profile()?;
                if request.action == "export" {
                    if let Some(path) = file_dialog(owner, true, &p.host_id, &self.dir) {
                        p.to_file(&path).map_err(|e| e.to_string())?;
                        notify(view, "notice", "Perfil exportado.");
                    }
                } else {
                    let link = p.to_link()?;
                    if request.action == "copy_link" {
                        if !crate::clipboard::copy_text(owner, &link) {
                            return Err("No se pudo copiar el enlace.".into());
                        }
                        notify(view, "notice", "¡Copiado!");
                    } else {
                        use qrcode::{Color, QrCode};
                        let qr = QrCode::new(link.as_bytes())
                            .map_err(|_| "Perfil demasiado grande para el código QR.")?;
                        let rows: Vec<String> = (0..qr.width())
                            .map(|y| {
                                (0..qr.width())
                                    .map(|x| if qr[(x, y)] == Color::Dark { '1' } else { '0' })
                                    .collect()
                            })
                            .collect();
                        self.generated_link = link;
                        emit(view, json!({"kind":"qr","rows":rows}));
                    }
                }
            }
            "copy_generated_link" => {
                if !crate::clipboard::copy_text(owner, &self.generated_link) {
                    return Err("No se pudo copiar el enlace.".into());
                }
                notify(view, "notice", "¡Copiado!");
            }
            "copy_logs" => {
                if !crate::clipboard::copy_text(owner, &self.logs) {
                    return Err("No se pudieron copiar los logs.".into());
                }
                notify(view, "notice", "Logs copiados.");
            }
            "copy_ip" => {
                let ip = self.ips.first().ok_or("No hay una IP LAN detectada.")?;
                if !crate::clipboard::copy_text(owner, ip) {
                    return Err("No se pudo copiar la IP.".into());
                }
                notify(view, "notice", "¡IP copiada!");
            }
            "start" | "connect" => {
                if self.running.is_some() {
                    return Err("Ya existe una sesión activa.".into());
                }
                let args = if self.role == Role::Host {
                    self.save_host(&request)?;
                    let host = self.host.as_ref().unwrap();
                    args_for(&host.profile, Some(host))
                } else {
                    self.save_client(request.profile.ok_or("Selecciona un perfil.")?)?;
                    let list = self.profiles.as_ref().unwrap();
                    args_for(&list.profiles[list.selected], None)
                };
                self.running = Some(Session::spawn(&args).map_err(|e| e.to_string())?);
                self.client_snapshot = None;
                if self.role == Role::Host {
                    self.cloud.sync_needed = true;
                }
                self.status = "INICIANDO".into();
                self.tone = "idle";
                if self.last_vps_error.take().is_some() {
                    notify(view, "vps_error", "");
                }
                self.logs.clear();
                notify(view, "error", "");
                self.emit_status(view);
                if self.role != Role::Host {
                    window.set_visible(false);
                }
            }
            "minimize_to_tray" => {
                let file = self.dir.join("vikingo-host.ini");
                let mut ini = Ini::load(&file).map_err(|e| e.to_string())?;
                ini.set(
                    "minimize_to_tray",
                    if request.enabled { "true" } else { "false" },
                );
                ini.save(&file).map_err(|e| e.to_string())?;
                self.minimize_to_tray = request.enabled;
            }
            "startup" => {
                windows_product::set_startup(request.enabled).map_err(|e| e.to_string())?;
            }
            "associate" => {
                windows_product::associate(!windows_product::associated())
                    .map_err(|e| e.to_string())?;
                self.emit_state(view, "state");
            }
            "check_updates" => {
                self.updates = Some(cloud_ui::check_release());
                notify(view, "notice", "Buscando actualizaciones...");
            }
            "download_update" => {
                if let Some(url) = self.release_url.as_ref() {
                    let path = crate::ui_common::wide(url);
                    unsafe {
                        ShellExecuteW(
                            Some(owner),
                            w!("open"),
                            PCWSTR(path.as_ptr()),
                            None,
                            None,
                            SW_SHOWNORMAL,
                        );
                    }
                }
            }
            "audio_apps" => {
                if self.role == Role::Host {
                    emit(
                        view,
                        json!({"kind":"audio_apps","data":vikingo_host::audio_applications()}),
                    );
                }
            }
            "monitor_next" | "privacy" => {
                if self.role != Role::Host {
                    return Err("Acción exclusiva del host.".into());
                }
                let session = self.running.as_mut().ok_or("Host detenido")?;
                let command = if request.action == "monitor_next" {
                    "MONITOR 255".into()
                } else {
                    format!("PRIVACY {}", u8::from(request.enabled))
                };
                session.command(&command).map_err(|e| e.to_string())?;
            }
            "perm" | "kick" => {
                if self.role != Role::Host {
                    return Err("Acción exclusiva del host.".into());
                }
                let session = self.running.as_mut().ok_or("Host detenido")?;
                let command = if request.action == "kick" {
                    format!("KICK {}", request.id)
                } else {
                    format!(
                        "PERM {} {} {}",
                        request.id,
                        u8::from(request.input),
                        u8::from(request.gamepad)
                    )
                };
                session.command(&command).map_err(|e| e.to_string())?;
            }
            "stop" => {
                if self.role == Role::Host {
                    if let Some(session) = self.running.as_mut() {
                        self.restart_host = false;
                        session.request_stop();
                        self.status = "DETENIENDO".into();
                        self.tone = "idle";
                        self.emit_status(view);
                    }
                }
            }
            "install" => {
                if self.role != Role::Host {
                    return Err("Acción exclusiva del host.".into());
                }
                let installer = self.dir.join("ViGEmBus_Setup.exe");
                if !installer.is_file() {
                    return Err("No se encontró ViGEmBus_Setup.exe.".into());
                }
                let path = crate::ui_common::wide(&installer.to_string_lossy());
                let result = unsafe {
                    ShellExecuteW(
                        Some(owner),
                        w!("open"),
                        PCWSTR(path.as_ptr()),
                        None,
                        None,
                        SW_SHOWNORMAL,
                    )
                };
                if result.0 as usize <= 32 {
                    return Err("No se pudo iniciar el instalador ViGEmBus.".into());
                }
            }
            _ => return Err("Acción desconocida.".into()),
        }
        Ok(())
    }
    fn tick(&mut self, view: &WebView, window: &tao::window::Window, control: &mut ControlFlow) {
        if let Some(result) = self.updates.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.updates = None;
            if let Some((tag, url)) = result {
                self.release_url = Some(url);
                emit(view, json!({"kind":"update","tag":tag}));
            }
        }
        let mut dirty = false;
        if self.last_check.elapsed() >= Duration::from_secs(3) {
            self.last_check = Instant::now();
            if let Some(check) = self.vigem {
                let ready = check();
                dirty |= ready != self.vigem_ready;
                self.vigem_ready = ready;
            }
        }
        if let Some(session) = self.running.as_mut() {
            if session.drain() {
                self.logs = session.lines.join("\n");
                if self.role == Role::Host {
                    if let Some(clients) = session.lines.iter().rev().find_map(|l| {
                        l.strip_prefix("[host-clients] ")
                            .and_then(|s| serde_json::from_str::<Value>(s).ok())
                    }) {
                        if self.client_snapshot.as_ref() != Some(&clients) {
                            emit(view, json!({"kind":"host_clients","data":clients}));
                            self.client_snapshot = Some(clients);
                        }
                    }
                }
                dirty = true;
                if self.role == Role::Host && self.status != "DETENIENDO" {
                    if let Some(status) = evaluate_host_status(&session.lines) {
                        self.status = status.label.into();
                        self.tone = status.tone;
                        if self.last_vps_error != status.vps_error {
                            self.last_vps_error = status.vps_error;
                            notify(
                                view,
                                "vps_error",
                                self.last_vps_error.as_deref().unwrap_or(""),
                            );
                        }
                    }
                }
            }
            match session.child.try_wait() {
                Ok(Some(exit)) => {
                    session.drain();
                    self.logs = session.lines.join("\n");
                    if !exit.success() {
                        let error = session
                            .lines
                            .iter()
                            .rev()
                            .find(|line| !line.trim().is_empty())
                            .cloned()
                            .unwrap_or_else(|| format!("Proceso terminado ({exit})."));
                        notify(view, "error", &error);
                    }
                    self.running = None;
                    self.client_snapshot = None;
                    if self.restart_host && !self.closing {
                        self.restart_host = false;
                        if let Some(host) = &self.host {
                            match Session::spawn(&args_for(&host.profile, Some(host))) {
                                Ok(session) => {
                                    self.running = Some(session);
                                    self.status = "INICIANDO".into();
                                    self.logs.clear();
                                    self.emit_status(view);
                                    return;
                                }
                                Err(error) => notify(view, "error", &error.to_string()),
                            }
                        }
                    }
                    self.tone = "idle";
                    if self.last_vps_error.take().is_some() {
                        notify(view, "vps_error", "");
                    }
                    self.status = if self.role == Role::Host {
                        "DETENIDO".into()
                    } else {
                        "LISTO".into()
                    };
                    dirty = true;
                    window.set_visible(true);
                    if self.closing {
                        *control = ControlFlow::Exit;
                    }
                }
                Err(error) => {
                    notify(view, "error", &error.to_string());
                }
                Ok(None) => {}
            }
        }
        if dirty {
            self.emit_status(view);
        }
        let online = self.running.is_some() && self.role == Role::Host && self.tone == "online";
        let (cloud_dirty, connect) = self.cloud.tick(
            self.host
                .as_ref()
                .filter(|_| self.role == Role::Host)
                .map(|h| &h.profile),
            online,
        );
        if let Some(notice) = self.cloud.last_notice.take() {
            notify(view, "notice", &notice);
        }
        if cloud_dirty {
            if let Some(host) = self.host.as_mut().filter(|_| self.role == Role::Host) {
                if host.profile.vps.is_empty() && !self.cloud.default_vps.is_empty() {
                    host.profile.vps = self.cloud.default_vps.clone();
                    host.profile.vps_secret = self.cloud.default_vps_secret.clone();
                    match host.save(&self.dir) {
                        Ok(()) => {
                            self.cloud.sync_needed |= online;
                            if self.status != "DETENIENDO" {
                                if let Some(session) = self.running.as_mut() {
                                    self.restart_host = true;
                                    session.request_stop();
                                    self.status = "DETENIENDO".into();
                                    self.tone = "idle";
                                }
                            }
                            self.emit_state(view, "state");
                        }
                        Err(error) => {
                            host.profile.vps.clear();
                            host.profile.vps_secret.clear();
                            notify(view, "error", &error.to_string());
                        }
                    }
                }
            }
            self.emit_cloud(view);
        }
        if let Some((profile, save)) = connect {
            if let Err(e) = self.connect_cloud(profile, save, view, window) {
                notify(view, "error", &e);
            }
        }
    }
}
pub fn runtime_error(error: &dyn std::fmt::Display) {
    let message=crate::ui_common::wide(&format!("No se pudo iniciar Microsoft Edge WebView2. Instala Microsoft Edge WebView2 Runtime para usar el launcher v2.8.0.\n\n{error}"));
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(message.as_ptr()),
            w!("VikingoStream"),
            MB_OK | MB_ICONERROR,
        );
    }
}
pub fn run(
    mut monitors: Vec<String>,
    mut mic_outputs: Vec<String>,
    mut mic_inputs: Vec<String>,
    vigem: Option<fn() -> bool>,
    initial: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = folder()?;
    monitors.insert(0, "Monitor principal (automático)".into());
    mic_outputs.insert(0, "Desactivado".into());
    mic_inputs.insert(0, "Predeterminado".into());
    let host_config = Some(HostConfig::load(&dir)?);
    let mut profiles = Some(Profiles::load(&dir)?);
    let minimized = initial == Some("--minimized");
    let minimize_to_tray =
        Ini::load(&dir.join("vikingo-host.ini"))?.get("minimize_to_tray", "false") == "true";
    if let (Some(value), Some(profiles)) = (initial.filter(|_| !minimized), profiles.as_mut()) {
        let p = if value.starts_with("vikingo://") {
            ConnectionProfile::from_link(value).map_err(io::Error::other)?
        } else {
            ConnectionProfile::from_file(Path::new(value))?
        };
        profiles.add(p, &dir)?;
    }
    let mut state = Launcher {
        role: if minimized {
            Role::Host
        } else if initial.is_some() {
            Role::Client
        } else {
            Role::Welcome
        },
        mic_inputs,
        mic_outputs,
        dir,
        host: host_config,
        profiles,
        monitors,
        ips: local_ips().iter().map(ToString::to_string).collect(),
        vigem,
        running: None,
        closing: false,
        restart_host: false,
        last_check: Instant::now(),
        vigem_ready: vigem.is_some_and(|check| check()),
        tone: "idle",
        last_vps_error: None,
        status: "LISTO".into(),
        logs: String::new(),
        generated_link: String::new(),
        cloud: cloud_ui::CloudUi::new(),
        updates: Some(cloud_ui::check_release()),
        release_url: None,
        minimize_to_tray,
        client_snapshot: None,
    };
    let tray_event = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let tray_hook = tray_event.clone();
    let mut events = EventLoopBuilder::<String>::with_user_event()
        .with_msg_hook(move |msg| {
            if let Some(action) = windows_product::tray_action(msg) {
                if action != 0 {
                    tray_hook.store(action, std::sync::atomic::Ordering::Release);
                }
                true
            } else {
                false
            }
        })
        .build();
    let window = WindowBuilder::new()
        .with_title("VikingoStream v2.8.0")
        .with_inner_size(LogicalSize::new(960., 700.))
        .with_min_inner_size(LogicalSize::new(560., 520.))
        .with_theme(Some(Theme::Dark))
        .with_visible(false)
        .build(&events)?;
    if let Some(monitor) = window
        .current_monitor()
        .or_else(|| window.primary_monitor())
    {
        let pos = monitor.position();
        let size = monitor.size();
        let outer = window.outer_size();
        window.set_outer_position(PhysicalPosition::new(
            pos.x + (size.width.saturating_sub(outer.width) / 2) as i32,
            pos.y + (size.height.saturating_sub(outer.height) / 2) as i32,
        ));
    }
    let hwnd = HWND(window.hwnd() as *mut _);
    let tray = windows_product::Tray::new(hwnd).ok();
    unsafe {
        let dark = 1i32;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const i32).cast(),
            4,
        );
    }
    let mut runtime_dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    runtime_dir.push("VikingoStream");
    runtime_dir.push("webview");
    fs::create_dir_all(&runtime_dir)?;
    let mut context = WebContext::new(Some(runtime_dir));
    let html = include_str!("launcher/index.html")
        .replace("{{STYLE}}", include_str!("launcher/style.css"))
        .replace("{{SCRIPT}}", include_str!("launcher/app.js"));
    let proxy = events.create_proxy();
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(html)
        .with_background_color((14, 16, 21, 255))
        .with_devtools(false)
        .with_navigation_handler(|url| url == "about:blank" || url.starts_with("data:text/html"))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |request| {
            if request.body().len() <= 64 * 1024 {
                let _ = proxy.send_event(request.body().clone());
            }
        })
        .build(&window)?;
    if minimized && tray.is_some() {
        if let Some(host) = state.host.as_ref() {
            state.running = Some(Session::spawn(&args_for(&host.profile, Some(host)))?);
            state.status = "INICIANDO".into();
            state.cloud.sync_needed = true;
        }
    } else {
        window.set_visible(true);
    }
    events.run_return(|event, _, control| {
        *control = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(50));
        match event {
            Event::UserEvent(body) => match serde_json::from_str::<Request>(&body) {
                Ok(request) => {
                    if let Err(error) = state.request(request, &view, &window, hwnd) {
                        notify(&view, "error", &error);
                    }
                }
                Err(error) => notify(
                    &view,
                    "error",
                    &format!("Datos de configuración inválidos: {error}"),
                ),
            },
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if tray.is_some()
                    && state.minimize_to_tray
                    && state.role == Role::Host
                    && state.running.is_some()
                {
                    window.set_visible(false);
                } else if state.role == Role::Host && state.running.is_some() {
                    state.closing = true;
                    if let Some(session) = state.running.as_mut() {
                        session.request_stop()
                    }
                    state.status = "DETENIENDO".into();
                    state.tone = "idle";
                    state.emit_status(&view);
                } else {
                    *control = ControlFlow::Exit;
                }
            }
            Event::MainEventsCleared => {
                match tray_event.swap(0, std::sync::atomic::Ordering::AcqRel) {
                    1 => {
                        window.set_visible(true);
                        window.set_focus();
                    }
                    2 => {
                        if state.role == Role::Host && state.running.is_some() {
                            if let Some(session) = state.running.as_mut() {
                                session.request_stop();
                            }
                            state.status = "DETENIENDO".into();
                            state.emit_status(&view);
                        } else if state.running.is_none() {
                            if let Some(host) = state.host.as_ref() {
                                match Session::spawn(&args_for(&host.profile, Some(host))) {
                                    Ok(session) => {
                                        state.role = Role::Host;
                                        state.running = Some(session);
                                        state.status = "INICIANDO".into();
                                        state.cloud.sync_needed = true;
                                        state.emit_state(&view, "state");
                                    }
                                    Err(error) => notify(&view, "error", &error.to_string()),
                                }
                            }
                        }
                    }
                    3 => {
                        if state.role == Role::Host && state.running.is_some() {
                            state.closing = true;
                            if let Some(session) = state.running.as_mut() {
                                session.request_stop();
                            }
                        } else if let Some(session) = state.running.as_mut() {
                            let _ = session.child.kill();
                            let _ = session.child.wait();
                            *control = ControlFlow::Exit;
                        } else {
                            *control = ControlFlow::Exit;
                        }
                    }
                    _ => {}
                }
                state.tick(&view, &window, control);
            }
            _ => {}
        }
    });
    Ok(())
}

#[cfg(test)]
#[test]
fn role_switch_requires_stopped_session() {
    assert!(change_role(Role::Host, Role::Client, true).is_err());
    assert!(change_role(Role::Client, Role::Welcome, true).is_err());
    assert_eq!(
        change_role(Role::Host, Role::Client, false),
        Ok(Role::Client)
    );
    assert_eq!(
        change_role(Role::Client, Role::Welcome, false),
        Ok(Role::Welcome)
    );
}
