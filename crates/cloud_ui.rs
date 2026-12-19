use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs, io,
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use vikingo_proto::profile::ConnectionProfile;
use windows::{
    core::{w, Error, PCWSTR},
    Win32::{
        Foundation::{LocalFree, HLOCAL},
        Networking::WinHttp::*,
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    },
};
const DEFAULT_URL: &str = "https://stream.vikingonet.com";
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}
fn url(input: &str) -> Result<String, String> {
    let parsed = url::Url::parse(input.trim()).map_err(|_| "URL cloud inválida.")?;
    let host = parsed.host_str().ok_or("Servidor cloud inválido.")?;
    if !(parsed.scheme() == "https"
        || (parsed.scheme() == "http" && matches!(host, "127.0.0.1" | "localhost" | "[::1]")))
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.path() != "/"
    {
        return Err("Usa HTTPS para la nube; HTTP solo se permite en loopback.".into());
    }
    Ok(parsed.origin().ascii_serialization())
}
fn winhttp_message(error: Error) -> String {
    match error.code().0 as u32 {
        0x80072EE2 => "Tiempo de espera agotado. Revisa tu conexión a internet o DNS.".into(),
        0x80072EE7 => "No se pudo resolver el servidor. Revisa el DNS o la VPN.".into(),
        _ => "No se pudo comunicar con el servidor. Revisa tu conexión a internet.".into(),
    }
}
struct Handle(*mut core::ffi::c_void);
impl Handle {
    fn check(raw: *mut core::ffi::c_void) -> Result<Self, String> {
        if raw.is_null() {
            Err(winhttp_message(Error::from_thread()))
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}
#[derive(Clone)]
struct HttpError {
    status: u32,
    message: String,
}
fn http(
    base: &str,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, HttpError> {
    let result = (|| -> Result<Value, HttpError> {
        let err = |message: String| HttpError { status: 0, message };
        let parsed = url::Url::parse(base).map_err(|e| err(e.to_string()))?;
        let server = wide(
            parsed
                .host_str()
                .ok_or_else(|| err("Servidor inválido.".into()))?,
        );
        let port = parsed
            .port_or_known_default()
            .ok_or_else(|| err("Puerto inválido.".into()))?;
        let verb = wide(method);
        let object = wide(path);
        let bytes = body
            .map(serde_json::to_vec)
            .transpose()
            .map_err(|e| err(e.to_string()))?
            .unwrap_or_default();
        let mut headers =
            String::from("Content-Type: application/json\r\nAccept: application/json\r\n");
        if let Some(token) = token {
            headers.push_str(&format!("Authorization: Bearer {token}\r\n"));
        }
        let headers: Vec<u16> = headers.encode_utf16().collect();
        unsafe {
            let session = Handle::check(WinHttpOpen(
                w!("VikingoStream/2.7.3"),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ))
            .map_err(err)?;
            WinHttpSetTimeouts(session.0, 6000, 6000, 10000, 10000)
                .map_err(|e| err(winhttp_message(e)))?;
            let connect =
                Handle::check(WinHttpConnect(session.0, PCWSTR(server.as_ptr()), port, 0))
                    .map_err(err)?;
            let flags = if parsed.scheme() == "https" {
                WINHTTP_FLAG_SECURE
            } else {
                WINHTTP_OPEN_REQUEST_FLAGS(0)
            };
            let request = Handle::check(WinHttpOpenRequest(
                connect.0,
                PCWSTR(verb.as_ptr()),
                PCWSTR(object.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                flags,
            ))
            .map_err(err)?;
            WinHttpSetOption(
                Some(request.0),
                WINHTTP_OPTION_DISABLE_FEATURE,
                Some(&WINHTTP_DISABLE_REDIRECTS.to_ne_bytes()),
            )
            .map_err(|e| err(winhttp_message(e)))?;
            WinHttpSendRequest(
                request.0,
                Some(&headers),
                (!bytes.is_empty()).then_some(bytes.as_ptr().cast()),
                bytes.len() as u32,
                bytes.len() as u32,
                0,
            )
            .map_err(|e| err(winhttp_message(e)))?;
            WinHttpReceiveResponse(request.0, std::ptr::null_mut())
                .map_err(|e| err(winhttp_message(e)))?;
            let mut status = 0u32;
            let mut size = 4;
            let mut index = 0;
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&mut status as *mut u32).cast()),
                &mut size,
                &mut index,
            )
            .map_err(|e| err(winhttp_message(e)))?;
            let mut response = vec![];
            let mut buffer = [0u8; 8192];
            loop {
                let mut read = 0;
                WinHttpReadData(
                    request.0,
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    &mut read,
                )
                .map_err(|e| err(winhttp_message(e)))?;
                if read == 0 {
                    break;
                }
                if response.len() + read as usize > 1024 * 1024 {
                    return Err(err("Respuesta cloud demasiado grande.".into()));
                }
                response.extend_from_slice(&buffer[..read as usize]);
            }
            let value: Value = serde_json::from_slice(&response)
                .unwrap_or_else(|_| json!({"error":"Respuesta del servidor inválida."}));
            if !(200..300).contains(&status) {
                return Err(HttpError {
                    status,
                    message: value["error"]
                        .as_str()
                        .unwrap_or("Error de servidor cloud.")
                        .into(),
                });
            }
            Ok(value)
        }
    })();
    result.map_err(|mut e| {
        if e.status == 0 {
            e.message = format!("No se pudo conectar con VikingoCloud: {}", e.message)
        }
        e
    })
}
fn protect(data: &[u8], encrypt: bool) -> io::Result<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if encrypt {
            CryptProtectData(
                &input,
                w!("VikingoCloud session"),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
        .map_err(io::Error::other)?;
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
        Ok(result)
    }
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn unhex(value: &str) -> Option<Vec<u8>> {
    if !value.is_ascii() || value.len() % 2 != 0 {
        return None;
    }
    (0..value.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&value[i..i + 2], 16).ok())
        .collect()
}
#[derive(Serialize, Deserialize)]
struct Saved {
    url: String,
    protected_token: Option<String>,
}
struct Job {
    epoch: u64,
    join_seq: u64,
    tag: &'static str,
    url: String,
    token: Option<String>,
    method: &'static str,
    path: String,
    body: Option<Value>,
}
struct Reply {
    path: String,
    epoch: u64,
    join_seq: u64,
    tag: &'static str,
    result: Result<Value, HttpError>,
}
fn session_file(dir: &std::path::Path) -> PathBuf {
    let unified = dir.join("cloud_session.json");
    if !unified.exists() {
        let candidates = ["cloud_host_session.json", "cloud_client_session.json"];
        let mut fallback = None;
        for name in candidates {
            if let Ok(bytes) = fs::read(dir.join(name)) {
                if let Ok(saved) = serde_json::from_slice::<Saved>(&bytes) {
                    if saved
                        .protected_token
                        .as_ref()
                        .and_then(|s| unhex(s))
                        .and_then(|v| protect(&v, false).ok())
                        .is_some()
                    {
                        fallback = Some(bytes);
                        break;
                    }
                    fallback.get_or_insert(bytes);
                }
            }
        }
        if let Some(bytes) = fallback {
            use std::io::Write;
            if let Ok(mut file) = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&unified)
            {
                if file.write_all(&bytes).is_err() {
                    let _ = fs::remove_file(&unified);
                }
            }
        }
    }
    unified
}
fn safe_host_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

pub struct CloudUi {
    file: Option<PathBuf>,
    url: String,
    token: Option<String>,
    user: Option<Value>,
    hosts: Vec<Value>,
    hosts_loaded: bool,
    pub last_notice: Option<String>,
    codes: Vec<Value>,
    requests: Vec<Value>,
    error: String,
    join: Option<Value>,
    join_state: String,
    join_save: bool,
    join_seq: u64,
    epoch: u64,
    tx: mpsc::Sender<Job>,
    rx: mpsc::Receiver<Reply>,
    inflight: usize,
    next_heartbeat: Instant,
    next_requests: Instant,
    next_refresh: Instant,
    next_poll: Instant,
    pub sync_needed: bool,
    pub default_vps: String,
    pub default_vps_secret: String,
    last_online: bool,
}
impl CloudUi {
    pub fn new() -> Self {
        let file = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("VikingoStream"))
            .map(|dir| session_file(&dir));
        Self::with_file(file)
    }
    fn with_file(file: Option<PathBuf>) -> Self {
        let saved = file
            .as_ref()
            .and_then(|file| fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok());
        let address = saved
            .as_ref()
            .and_then(|s| url(&s.url).ok())
            .unwrap_or_else(|| DEFAULT_URL.into());
        let token = saved
            .and_then(|s| s.protected_token)
            .and_then(|s| unhex(&s))
            .and_then(|v| protect(&v, false).ok())
            .and_then(|v| String::from_utf8(v).ok())
            .filter(|s| s.len() == 64);
        let (tx, work) = mpsc::channel::<Job>();
        let (done, rx) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(job) = work.recv() {
                let result = http(
                    &job.url,
                    job.token.as_deref(),
                    job.method,
                    &job.path,
                    job.body.as_ref(),
                );
                if done
                    .send(Reply {
                        epoch: job.epoch,
                        join_seq: job.join_seq,
                        tag: job.tag,
                        path: job.path,
                        result,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let now = Instant::now();
        let mut ui = Self {
            file,
            url: address,
            token,
            user: None,
            hosts: vec![],
            hosts_loaded: false,
            last_notice: None,
            codes: vec![],
            requests: vec![],
            error: String::new(),
            join: None,
            join_state: String::new(),
            join_save: false,
            join_seq: 0,
            epoch: 0,
            tx,
            rx,
            inflight: 0,
            next_heartbeat: now,
            next_requests: now,
            next_refresh: now,
            next_poll: now,
            sync_needed: false,
            default_vps: String::new(),
            default_vps_secret: String::new(),
            last_online: false,
        };
        if ui.token.is_some() {
            ui.job("me", "GET", "/api/v1/auth/me".into(), None, true);
        }
        ui
    }
    pub fn switch_role(&mut self, _host: bool) {
        self.next_refresh = Instant::now();
        self.join_seq += 1;
        self.join = None;
        self.join_state.clear();
        self.requests.clear();
    }
    fn save(&self) -> Result<(), String> {
        let Some(file) = &self.file else {
            return Err("No se encontró LOCALAPPDATA.".into());
        };
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let protected_token = self
            .token
            .as_ref()
            .map(|s| protect(s.as_bytes(), true).map(|b| hex(&b)))
            .transpose()
            .map_err(|e| e.to_string())?;
        let saved = Saved {
            url: self.url.clone(),
            protected_token,
        };
        let tmp = file.with_extension("tmp");
        fs::write(
            &tmp,
            serde_json::to_vec_pretty(&saved).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        fs::rename(tmp, file).map_err(|e| e.to_string())
    }
    fn job(
        &mut self,
        tag: &'static str,
        method: &'static str,
        path: String,
        body: Option<Value>,
        authenticated: bool,
    ) {
        let token = if authenticated {
            self.token.clone()
        } else {
            None
        };
        if self
            .tx
            .send(Job {
                epoch: self.epoch,
                join_seq: self.join_seq,
                tag,
                url: self.url.clone(),
                token,
                method,
                path,
                body,
            })
            .is_ok()
        {
            self.inflight += 1;
        }
    }
    pub fn state(&self) -> Value {
        let hosts:Vec<_>=self.hosts.iter().map(|h|json!({"host_id":h["host_id"],"display_name":h["display_name"],"online":h["online"],"fps":h["profile"]["fps"],"bitrate":h["profile"]["bitrate"],"resolution":h["profile"]["resolution"]})).collect();
        json!({"url":self.url,"user":self.user,"has_session":self.token.is_some(),"hosts":hosts,"codes":self.codes,"requests":self.requests,"error":self.error,"join_status":self.join_state,"join_host":self.join.as_ref().and_then(|v|v["host_name"].as_str()),"busy":self.inflight!=0,"hostsLoaded":self.hosts_loaded})
    }
    pub fn profile(&self, index: usize, id: Option<&str>) -> Result<ConnectionProfile, String> {
        let item = match id {
            Some(id) => self
                .hosts
                .iter()
                .find(|host| host["host_id"].as_str() == Some(id)),
            None => self.hosts.get(index),
        }
        .ok_or("Host cloud no disponible.")?;
        serde_json::from_value::<ConnectionProfile>(item["profile"].clone())
            .map_err(|e| e.to_string())?
            .validated()
    }
    fn reset(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.token = None;
        self.user = None;
        self.default_vps.clear();
        self.default_vps_secret.clear();
        self.hosts.clear();
        self.hosts_loaded = false;
        self.sync_needed = false;
        self.last_online = false;
        self.codes.clear();
        self.requests.clear();
        self.join = None;
        self.join_state.clear();
        self.join_seq += 1;
    }
    fn protected_action(&self) -> Result<(), String> {
        if self.user.is_none() || self.token.is_none() {
            Err("Inicia sesión en VikingoCloud.".into())
        } else {
            Ok(())
        }
    }
    pub fn delete_host(&mut self, id: &str) {
        if self.protected_action().is_ok() && safe_host_id(id) {
            self.job(
                "delete_host",
                "DELETE",
                format!("/api/v1/hosts/{id}"),
                None,
                true,
            );
        }
    }
    pub fn action(
        &mut self,
        action: &str,
        data: &Value,
        host_id: Option<&str>,
    ) -> Result<(), String> {
        let get = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or("");
        self.error.clear();
        match action {
            "cloud_url" => {
                let next = url(get("url"))?;
                if next != self.url {
                    if self.token.is_some() {
                        return Err("Cierra sesión antes de cambiar el servidor cloud.".into());
                    }
                    self.reset();
                    self.url = next;
                    self.save()?;
                }
            }
            "cloud_login" | "cloud_register" => {
                if self.token.is_some() {
                    return Err("Ya hay una sesión cloud.".into());
                }
                if self.inflight != 0 {
                    return Err("Espera a que finalice la solicitud anterior.".into());
                }
                let path = if action == "cloud_login" {
                    "login"
                } else {
                    "register"
                };
                self.job("auth","POST",format!("/api/v1/auth/{path}"),Some(json!({"email":get("email"),"password":get("password"),"display_name":get("display_name"),"device_name":if host_id.is_some(){"Host"}else{"Cliente"}})),false);
            }
            "cloud_logout" => {
                if self.token.is_some() {
                    self.job(
                        "logout",
                        "POST",
                        "/api/v1/auth/logout".into(),
                        Some(json!({})),
                        true,
                    )
                } else {
                    self.reset();
                    self.save()?;
                }
            }
            "cloud_delete_host" => {
                self.protected_action()?;
                let id = get("host_id");
                if !safe_host_id(id)
                    || host_id.is_some()
                    || !self.hosts.iter().any(|h| h["host_id"].as_str() == Some(id))
                {
                    return Err("Equipo no disponible.".into());
                }
                self.delete_host(id);
            }
            "cloud_refresh" => {
                self.protected_action()?;
                if let Some(id) = host_id {
                    self.job(
                        "codes",
                        "GET",
                        format!("/api/v1/hosts/{id}/codes"),
                        None,
                        true,
                    )
                } else {
                    self.job("hosts", "GET", "/api/v1/hosts".into(), None, true)
                }
            }
            "cloud_code" => {
                self.protected_action()?;
                let id = host_id.ok_or("Acción exclusiva del host.")?;
                self.job("code","POST",format!("/api/v1/hosts/{id}/codes"),Some(json!({"kind":get("kind"),"regenerate":data["regenerate"].as_bool().unwrap_or(false)})),true)
            }
            "cloud_revoke" => {
                self.protected_action()?;
                let code = get("code");
                if !self.codes.iter().any(|c| c["code"].as_str() == Some(code)) {
                    return Err("Código no disponible.".into());
                }
                self.job(
                    "code",
                    "DELETE",
                    format!("/api/v1/codes/{code}"),
                    None,
                    true,
                )
            }
            "cloud_join" => {
                if host_id.is_some() {
                    return Err("Acción exclusiva del cliente.".into());
                }
                if matches!(self.join_state.as_str(), "submitting" | "pending") {
                    return Err("Ya hay una solicitud pendiente.".into());
                }
                self.join_seq += 1;
                self.join = None;
                self.join_state = "submitting".into();
                self.join_save = data["save"].as_bool().unwrap_or(false);
                self.job(
                    "join",
                    "POST",
                    "/api/v1/codes/join".into(),
                    Some(json!({"code":get("code"),"requester_name":get("requester_name")})),
                    self.token.is_some(),
                );
            }
            "cloud_cancel" => {
                self.join_seq += 1;
                self.join = None;
                self.join_state.clear();
            }
            "cloud_decision" => {
                self.protected_action()?;
                let id = get("id");
                if !self.requests.iter().any(|r| r["id"].as_str() == Some(id)) {
                    return Err("Solicitud no disponible.".into());
                }
                self.job(
                    "decision",
                    "POST",
                    format!("/api/v1/requests/{id}/decision"),
                    Some(json!({"approved":data["approved"].as_bool().unwrap_or(false)})),
                    true,
                )
            }
            _ => return Err("Acción cloud desconocida.".into()),
        }
        Ok(())
    }
    // Called from the launcher timer, all actual HTTP runs on the worker.
    pub fn tick(
        &mut self,
        host: Option<&ConnectionProfile>,
        online: bool,
    ) -> (bool, Option<(ConnectionProfile, bool)>) {
        let previous_inflight = self.inflight;
        let mut dirty = false;
        let mut connect = None;
        while let Ok(reply) = self.rx.try_recv() {
            self.inflight = self.inflight.saturating_sub(1);
            if reply.epoch != self.epoch
                || (matches!(reply.tag, "join" | "poll") && reply.join_seq != self.join_seq)
            {
                continue;
            }
            dirty = true;
            match reply.result {
                Ok(value) => {
                    self.error.clear();
                    if matches!(reply.tag, "auth" | "me" | "publish") {
                        if let Some(vps) = value["default_vps"].as_str() {
                            self.default_vps = vps.into();
                            self.default_vps_secret =
                                value["default_vps_secret"].as_str().unwrap_or("").into();
                        }
                        if reply.tag == "publish" && self.default_vps.is_empty() {
                            self.default_vps = value["vps"].as_str().unwrap_or("").into();
                            self.default_vps_secret =
                                value["vps_secret"].as_str().unwrap_or("").into();
                        }
                    }
                    match reply.tag {
                        "auth" => {
                            self.last_notice = Some(
                                if reply.path.ends_with("/register") {
                                    "Cuenta creada. Sesión iniciada."
                                } else {
                                    "Sesión iniciada."
                                }
                                .into(),
                            );
                            self.token = value["token"].as_str().map(str::to_owned);
                            self.user = Some(value["user"].clone());
                            if let Err(error) = self.save() {
                                self.error = error;
                            }
                            self.sync_needed |= online;
                            self.next_refresh = Instant::now();
                        }
                        "me" => {
                            self.user = Some(value["user"].clone());
                            self.sync_needed |= online;
                            self.next_refresh = Instant::now();
                        }
                        "logout" => {
                            self.reset();
                            self.last_notice = Some("Sesión cerrada.".into());
                            if let Err(e) = self.save() {
                                self.error = e;
                            }
                        }
                        "hosts" => {
                            self.hosts = value["hosts"].as_array().cloned().unwrap_or_default();
                            self.hosts_loaded = true;
                        }
                        "delete_host" => {
                            let id = reply.path.strip_prefix("/api/v1/hosts/").unwrap_or("");
                            self.hosts.retain(|h| h["host_id"].as_str() != Some(id));
                            self.sync_needed = false;
                            self.last_notice = Some("Equipo eliminado de tu cuenta.".into());
                            self.next_refresh = Instant::now();
                        }
                        "publish" => {
                            self.next_refresh = Instant::now();
                            self.next_heartbeat = Instant::now() + Duration::from_secs(10);
                        }
                        "codes" => {
                            self.codes = value["codes"].as_array().cloned().unwrap_or_default()
                        }
                        "code" => {
                            if let Some(profile) = host {
                                self.job(
                                    "codes",
                                    "GET",
                                    format!("/api/v1/hosts/{}/codes", profile.host_id),
                                    None,
                                    true,
                                );
                            }
                            self.next_refresh = Instant::now();
                        }
                        "requests" => {
                            self.requests =
                                value["requests"].as_array().cloned().unwrap_or_default()
                        }
                        "decision" => {
                            self.requests.clear();
                            self.next_requests = Instant::now();
                            self.next_refresh = Instant::now();
                        }
                        "join" => {
                            self.join = Some(value);
                            self.join_state = "pending".into();
                            self.next_poll = Instant::now();
                        }
                        "poll" => {
                            let status = value["status"].as_str().unwrap_or("expired");
                            self.join_state = status.into();
                            if status == "approved" {
                                match serde_json::from_value::<ConnectionProfile>(
                                    value["profile"].clone(),
                                )
                                .map_err(|e| e.to_string())
                                .and_then(|p| p.validated())
                                {
                                    Ok(p) => connect = Some((p, self.join_save)),
                                    Err(e) => self.error = e,
                                }
                                self.join = None;
                            } else if status != "pending" {
                                self.join = None;
                            }
                        }
                        _ => {}
                    }
                }
                Err(e) => {
                    if reply.tag == "logout"
                        || e.status == 401
                            && self.token.is_some()
                            && !matches!(reply.tag, "auth" | "poll")
                    {
                        self.reset();
                        let _ = self.save();
                    }
                    if reply.tag == "publish" || reply.tag == "heartbeat" && e.status == 404 {
                        self.sync_needed = true;
                        self.next_refresh = Instant::now() + Duration::from_secs(5);
                    }
                    if reply.tag == "join" || reply.tag == "poll" {
                        self.join_state = "error".into();
                        self.join = None;
                    }
                    self.error = e.message;
                }
            }
        }
        if host.is_some() && online != self.last_online {
            self.last_online = online;
            self.sync_needed = true;
            self.next_refresh = Instant::now();
        }
        if !online && host.is_some() && !self.requests.is_empty() {
            self.requests.clear();
            dirty = true;
        }
        if self.inflight == 0 {
            let now = Instant::now();
            if self.user.is_some() {
                if let Some(profile) = host {
                    if self.sync_needed && now >= self.next_refresh {
                        self.sync_needed = false;
                        self.job(
                            "publish",
                            "PUT",
                            "/api/v1/hosts".into(),
                            Some(json!({"profile":profile,"online":online})),
                            true,
                        );
                    } else if online && now >= self.next_heartbeat {
                        self.next_heartbeat = now + Duration::from_secs(10);
                        self.job(
                            "heartbeat",
                            "POST",
                            format!("/api/v1/hosts/{}/heartbeat", profile.host_id),
                            Some(json!({})),
                            true,
                        );
                    } else if online && now >= self.next_requests {
                        self.next_requests = now + Duration::from_millis(1500);
                        self.job(
                            "requests",
                            "GET",
                            format!("/api/v1/hosts/{}/requests", profile.host_id),
                            None,
                            true,
                        );
                    } else if online && now >= self.next_refresh {
                        self.next_refresh = now + Duration::from_secs(10);
                        self.job(
                            "codes",
                            "GET",
                            format!("/api/v1/hosts/{}/codes", profile.host_id),
                            None,
                            true,
                        );
                    }
                } else if now >= self.next_refresh {
                    self.next_refresh = now + Duration::from_secs(15);
                    self.job("hosts", "GET", "/api/v1/hosts".into(), None, true);
                }
            }
            if self.inflight == 0 && now >= self.next_poll {
                if let Some(join) = &self.join {
                    let path = format!(
                        "/api/v1/requests/{}?poll_secret={}",
                        join["request_id"].as_str().unwrap_or(""),
                        join["poll_secret"].as_str().unwrap_or("")
                    );
                    self.next_poll = now + Duration::from_millis(800);
                    self.job("poll", "GET", path, None, false);
                }
            }
        }
        (dirty || previous_inflight != self.inflight, connect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cloud_url_allows_tls_and_only_loopback_http() {
        assert_eq!(
            url("http://127.0.0.1:38820").unwrap(),
            "http://127.0.0.1:38820"
        );
        assert_eq!(
            url(" https://stream.vikingonet.com/ ").unwrap(),
            DEFAULT_URL
        );
        assert!(url("http://stream.vikingonet.com").is_err());
        assert!(url("https://user:password@stream.vikingonet.com").is_err());
    }
    #[test]
    fn translates_winhttp_errors() {
        use windows::core::HRESULT;
        assert!(
            winhttp_message(Error::from_hresult(HRESULT(0x80072EE2u32 as i32)))
                .contains("Tiempo de espera")
        );
        assert!(
            winhttp_message(Error::from_hresult(HRESULT(0x80072EE7u32 as i32)))
                .contains("resolver el servidor")
        );
    }
    #[test]
    fn session_dpapi_roundtrip() {
        let plain = b"test bearer token";
        let encrypted = protect(plain, true).unwrap();
        assert_ne!(encrypted, plain);
        assert_eq!(protect(&encrypted, false).unwrap(), plain);
    }
}

#[cfg(test)]
#[test]
fn migrates_dpapi_session_once() {
    let dir = std::env::temp_dir().join(format!("vikingo-migration-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let saved = Saved {
        url: DEFAULT_URL.into(),
        protected_token: Some(hex(&protect(&[b'a'; 64], true).unwrap())),
    };
    let bytes = serde_json::to_vec(&saved).unwrap();
    let legacy = dir.join("cloud_client_session.json");
    fs::write(&legacy, &bytes).unwrap();
    let unified = session_file(&dir);
    assert_eq!(fs::read(&unified).unwrap(), bytes);
    fs::write(&legacy, b"changed").unwrap();
    assert_eq!(fs::read(session_file(&dir)).unwrap(), bytes);
    fs::remove_dir_all(dir).unwrap();
}

pub fn newer_version(local: &str, remote: &str) -> bool {
    fn triple(text: &str) -> Option<(u32, u32, u32)> {
        let text = text.strip_prefix('v').unwrap_or(text).split('+').next()?;
        if text.contains('-') {
            return None;
        }
        let mut parts = text.split('.');
        let version = (
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        );
        if parts.next().is_some() {
            None
        } else {
            Some(version)
        }
    }
    matches!((triple(local),triple(remote)),(Some(a),Some(b)) if b>a)
}
pub fn check_release() -> std::sync::mpsc::Receiver<Option<(String, String)>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let release = http(
            "https://api.github.com",
            None,
            "GET",
            "/repos/VikingoK150/VikingoStream/releases/latest",
            None,
        )
        .ok()
        .and_then(|value| {
            let tag = value["tag_name"].as_str()?;
            let url = value["html_url"].as_str()?;
            (newer_version("2.7.3", tag)
                && url.starts_with("https://github.com/VikingoK150/VikingoStream/releases/tag/"))
            .then(|| (tag.to_string(), url.to_string()))
        });
        let _ = tx.send(release);
    });
    rx
}
#[test]
fn release_version_order() {
    assert!(newer_version("v2.5.0", "v2.6.0"));
    assert!(!newer_version("v2.5.0", "v2.5.0"));
    assert!(!newer_version("2.5.0", "2.4.9"));
}

#[test]
fn delete_host_loopback_does_not_republish_on_role_switch() {
    use std::{
        net::TcpListener,
        process::{Command, Stdio},
    };
    struct Server(std::process::Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let executable = root.join("target/release/vikingo-cloud.exe");
    assert!(
        executable.is_file(),
        "Build vikingo-cloud --release before this integration test"
    );
    let dir = std::env::temp_dir().join(format!("vikingo-delete-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let bind = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = bind.local_addr().unwrap().to_string();
    drop(bind);
    let _server = Server(
        Command::new(executable)
            .args(["--bind", &address, "--db"])
            .arg(dir.join("cloud.sqlite"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut ui = CloudUi::with_file(Some(dir.join("session.json")));
    ui.url = format!("http://{address}");
    for _ in 0..100 {
        if std::net::TcpStream::connect(&address).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    let auth = http(
        &ui.url,
        None,
        "POST",
        "/api/v1/auth/register",
        Some(&json!({
            "email":"delete@example.test","password":"local-test-password","display_name":"Test"
        })),
    )
    .unwrap_or_else(|e| panic!("{}", e.message));
    ui.token = Some(auth["token"].as_str().unwrap().into());
    ui.user = Some(auth["user"].clone());
    let profile = ConnectionProfile {
        host_id: "pc.test".into(),
        token: "local-test-psk".into(),
        ..Default::default()
    };
    http(
        &ui.url,
        ui.token.as_deref(),
        "PUT",
        "/api/v1/hosts",
        Some(&json!({"profile":profile,"online":false})),
    )
    .unwrap_or_else(|e| panic!("{}", e.message));
    let wait = |ui: &mut CloudUi, host: Option<&ConnectionProfile>| {
        for _ in 0..300 {
            ui.tick(host, false);
            if ui.inflight == 0 {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("Cloud operation timed out");
    };
    wait(&mut ui, None);
    assert_eq!(ui.hosts.len(), 1);
    ui.action("cloud_delete_host", &json!({"host_id":"pc.test"}), None)
        .unwrap();
    wait(&mut ui, None);
    assert!(ui.hosts.is_empty());
    let database = rusqlite::Connection::open(dir.join("cloud.sqlite")).unwrap();
    let count: i64 = database
        .query_row(
            "SELECT COUNT(*) FROM cloud_hosts WHERE host_id = ?1",
            ["pc.test"],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    drop(database);
    assert_eq!(
        ui.last_notice.as_deref(),
        Some("Equipo eliminado de tu cuenta.")
    );
    ui.switch_role(true);
    wait(&mut ui, Some(&profile));
    assert!(!ui.sync_needed);
    let list = http(&ui.url, ui.token.as_deref(), "GET", "/api/v1/hosts", None)
        .unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(list["hosts"], json!([]));
    let database = rusqlite::Connection::open(dir.join("cloud.sqlite")).unwrap();
    let count: i64 = database
        .query_row(
            "SELECT COUNT(*) FROM cloud_hosts WHERE host_id = ?1",
            ["pc.test"],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    drop(database);
    drop(_server);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn validates_host_id_path_segment() {
    for id in ["pc.test", "PC-1", "pc_local"] {
        assert!(safe_host_id(id));
    }
    for id in ["", ".", "..", "pc/other", "pc?foo", "pc%2Fother", "pc#bar"] {
        assert!(!safe_host_id(id));
    }
}
