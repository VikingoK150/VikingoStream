use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::{
    body::Bytes,
    extract::{ConnectInfo, State},
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::any,
    Json, Router,
};
use rand::{rngs::OsRng, Rng, RngCore};
use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use vikingo_proto::profile::{normalize_vps_addr, ConnectionProfile};
const SESSION_TTL: i64 = 30 * 24 * 3600;
const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
type ApiResult = Result<Value, ApiError>;
#[derive(Debug)]
struct ApiError(StatusCode, String);
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}
fn bad(msg: impl Into<String>) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg.into())
}
fn unauthorized() -> ApiError {
    ApiError(
        StatusCode::UNAUTHORIZED,
        "Sesión o credenciales inválidas.".into(),
    )
}
fn missing() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "Recurso no disponible.".into())
}
impl From<rusqlite::Error> for ApiError {
    fn from(_: rusqlite::Error) -> Self {
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Error de almacenamiento.".into(),
        )
    }
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn random_hex(size: usize) -> String {
    let mut bytes = vec![0; size];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn hash(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn password_hash(password: &str) -> Result<String, ApiError> {
    Argon2::default()
        .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
        .map(|x| x.to_string())
        .map_err(|_| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Error de autenticación.".into(),
            )
        })
}
fn verify(password: &str, stored: &str) -> bool {
    PasswordHash::new(stored).is_ok_and(|h| {
        Argon2::default()
            .verify_password(password.as_bytes(), &h)
            .is_ok()
    })
}
fn text<'a>(body: &'a Value, field: &str) -> Result<&'a str, ApiError> {
    body.get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| bad(format!("Campo {field} requerido.")))
}
fn parse<T: DeserializeOwned>(value: Value) -> Result<T, ApiError> {
    serde_json::from_value(value).map_err(|_| bad("Datos JSON inválidos."))
}
fn valid_email(email: &str) -> bool {
    email.len() <= 254
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !local.contains('@')
                && !domain.contains('@')
        })
        && !email.chars().any(char::is_whitespace)
}
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
#[derive(Clone)]
struct App {
    db: Arc<Mutex<Connection>>,
    limits: Arc<Mutex<HashMap<IpAddr, (Instant, u8)>>>,
    default_vps: String,
    default_secret: String,
}
impl App {
    fn new(
        db: Connection,
        default_vps: String,
        default_secret: String,
    ) -> Result<Self, rusqlite::Error> {
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA busy_timeout=5000;
  CREATE TABLE IF NOT EXISTS users(id INTEGER PRIMARY KEY,email TEXT NOT NULL UNIQUE COLLATE NOCASE,password_hash TEXT NOT NULL,display_name TEXT NOT NULL,created_at INTEGER NOT NULL);
  CREATE TABLE IF NOT EXISTS sessions(token_hash TEXT PRIMARY KEY,user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,device_name TEXT NOT NULL,created_at INTEGER NOT NULL,expires_at INTEGER NOT NULL);
  CREATE TABLE IF NOT EXISTS cloud_hosts(id INTEGER PRIMARY KEY,owner_user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,host_id TEXT NOT NULL,display_name TEXT NOT NULL,profile_json TEXT NOT NULL,last_seen_at INTEGER NOT NULL,updated_at INTEGER NOT NULL,UNIQUE(owner_user_id,host_id));
  CREATE TABLE IF NOT EXISTS share_codes(code TEXT PRIMARY KEY,host_record_id INTEGER NOT NULL REFERENCES cloud_hosts(id) ON DELETE CASCADE,owner_user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,kind TEXT NOT NULL CHECK(kind IN ('temp','permanent')),expires_at INTEGER,max_uses INTEGER,uses INTEGER NOT NULL DEFAULT 0,revoked INTEGER NOT NULL DEFAULT 0,created_at INTEGER NOT NULL);
  CREATE TABLE IF NOT EXISTS join_requests(id TEXT PRIMARY KEY,poll_secret_hash TEXT NOT NULL,host_record_id INTEGER NOT NULL REFERENCES cloud_hosts(id) ON DELETE CASCADE,share_code TEXT NOT NULL REFERENCES share_codes(code) ON DELETE CASCADE,requester_name TEXT NOT NULL,requester_email TEXT,status TEXT NOT NULL CHECK(status IN ('pending','approved','denied','expired')),created_at INTEGER NOT NULL,expires_at INTEGER NOT NULL,resolved_at INTEGER);
  CREATE INDEX IF NOT EXISTS requests_host ON join_requests(host_record_id,status,expires_at); CREATE INDEX IF NOT EXISTS codes_host ON share_codes(host_record_id,revoked);")?;
        Ok(Self {
            db: Arc::new(Mutex::new(db)),
            limits: Arc::new(Mutex::new(HashMap::new())),
            default_vps,
            default_secret,
        })
    }
    fn defaults(&self, mut response: Value) -> Value {
        if !self.default_vps.is_empty() {
            response["default_vps"] = json!(self.default_vps);
            response["default_vps_secret"] = json!(self.default_secret);
        }
        response
    }
    fn rate(&self, ip: IpAddr) -> Result<(), ApiError> {
        let mut map = self.limits.lock().unwrap();
        let time = Instant::now();
        map.retain(|_, (start, _)| time.duration_since(*start) < Duration::from_secs(60));
        if !map.contains_key(&ip) && map.len() >= 16384 {
            return Err(ApiError(
                StatusCode::TOO_MANY_REQUESTS,
                "Demasiadas solicitudes.".into(),
            ));
        }
        let (_, count) = map.entry(ip).or_insert((time, 0));
        if *count >= 20 {
            return Err(ApiError(
                StatusCode::TOO_MANY_REQUESTS,
                "Demasiadas solicitudes. Intenta en un minuto.".into(),
            ));
        }
        *count += 1;
        Ok(())
    }
    fn dispatch(
        &self,
        method: &Method,
        path: &str,
        query: Option<&str>,
        bearer: Option<&str>,
        body: Value,
        ip: IpAddr,
    ) -> ApiResult {
        if method == Method::GET && path == "/health" {
            return Ok(json!({"ok":true,"version":"2.2.1"}));
        }
        let route = path.strip_prefix("/api/v1/").ok_or_else(missing)?;
        let parts: Vec<_> = route.split('/').collect();
        if route.starts_with("auth/") || route == "codes/join" {
            self.rate(ip)?;
        }
        let mut db = self.db.lock().unwrap();
        let t = now();
        // Expiry is checked at each sensitive read or mutation, even without periodic cleanup.
        db.execute("UPDATE join_requests SET status='expired',resolved_at=?1 WHERE status='pending' AND expires_at<=?1",[t])?;
        match (method, parts.as_slice()) {
            (&Method::POST, ["auth", "register"]) => {
                let email = text(&body, "email")?.to_ascii_lowercase();
                let password = body
                    .get("password")
                    .and_then(Value::as_str)
                    .ok_or_else(|| bad("Contraseña requerida."))?;
                let name = text(&body, "display_name")?;
                if !valid_email(&email)
                    || password.chars().count() < 8
                    || password.len() > 1024
                    || name.len() > 128
                {
                    return Err(bad(
                        "Correo, nombre o contraseña inválidos (mínimo 8 caracteres).",
                    ));
                }
                if db
                    .query_row("SELECT id FROM users WHERE email=?1", [&email], |r| {
                        r.get::<_, i64>(0)
                    })
                    .optional()?
                    .is_some()
                {
                    return Err(ApiError(
                        StatusCode::CONFLICT,
                        "Correo ya registrado.".into(),
                    ));
                }
                let password = password_hash(password)?;
                let tx = db.transaction()?;
                tx.execute("INSERT INTO users(email,password_hash,display_name,created_at) VALUES(?1,?2,?3,?4)",params![email,password,name,t])?;
                let id = tx.last_insert_rowid();
                let result = session(&tx, id, "registro", t)?;
                tx.commit()?;
                Ok(self.defaults(result))
            }
            (&Method::POST, ["auth", "login"]) => {
                let email = text(&body, "email")?;
                let password = body
                    .get("password")
                    .and_then(Value::as_str)
                    .filter(|p| p.len() <= 1024)
                    .ok_or_else(unauthorized)?;
                let stored = db
                    .query_row(
                        "SELECT id,password_hash FROM users WHERE email=?1",
                        [email],
                        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
                    )
                    .optional()?;
                let Some((id, stored)) = stored else {
                    return Err(unauthorized());
                };
                if !verify(password, &stored) {
                    return Err(unauthorized());
                }
                let device = body
                    .get("device_name")
                    .and_then(Value::as_str)
                    .unwrap_or("PC");
                if device.len() > 128 {
                    return Err(bad("Nombre de dispositivo inválido."));
                }
                session(&db, id, device, t).map(|value| self.defaults(value))
            }
            (&Method::POST, ["auth", "logout"]) => {
                let _ = authenticate(&db, bearer, t)?;
                db.execute(
                    "DELETE FROM sessions WHERE token_hash=?1",
                    [hash(bearer.unwrap())],
                )?;
                Ok(json!({"ok":true}))
            }
            (&Method::GET, ["auth", "me"]) => {
                let id = authenticate(&db, bearer, t)?;
                Ok(self.defaults(json!({"user":user(&db,id)?})))
            }
            (&Method::PUT, ["hosts"]) => {
                let id = authenticate(&db, bearer, t)?;
                let online = body
                    .get("online")
                    .map(|v| v.as_bool().ok_or_else(|| bad("Estado online inválido.")))
                    .transpose()?
                    .unwrap_or(true);
                let mut profile: ConnectionProfile =
                    parse(body.get("profile").cloned().unwrap_or(body))?;
                if !valid_id(&profile.host_id) {
                    return Err(bad("ID del host inválido."));
                }
                if profile.vps.is_empty() && !self.default_vps.is_empty() {
                    profile.vps = self.default_vps.clone();
                    if profile.vps_secret.is_empty() {
                        profile.vps_secret = self.default_secret.clone();
                    }
                }
                profile = profile.validated().map_err(bad)?;
                let stored =
                    serde_json::to_string(&profile).map_err(|_| bad("Perfil inválido."))?;
                db.execute("INSERT INTO cloud_hosts(owner_user_id,host_id,display_name,profile_json,last_seen_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(owner_user_id,host_id) DO UPDATE SET display_name=excluded.display_name,profile_json=excluded.profile_json,last_seen_at=excluded.last_seen_at,updated_at=excluded.updated_at",params![id,profile.host_id,profile.name,stored,if online {t} else {0},t])?;
                Ok(self.defaults(json!({"ok":true,"host_id":profile.host_id,"vps":profile.vps,"vps_secret":profile.vps_secret})))
            }
            (&Method::POST, ["hosts", host, "heartbeat"]) => {
                let uid = authenticate(&db, bearer, t)?;
                let id = host_record(&db, uid, host)?;
                db.execute(
                    "UPDATE cloud_hosts SET last_seen_at=?1 WHERE id=?2",
                    params![t, id],
                )?;
                Ok(json!({"ok":true}))
            }
            (&Method::GET, ["hosts"]) => {
                let id = authenticate(&db, bearer, t)?;
                let mut stmt=db.prepare("SELECT host_id,display_name,profile_json,last_seen_at FROM cloud_hosts WHERE owner_user_id=?1 ORDER BY display_name")?;
                let rows = stmt.query_map([id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                })?;
                let mut hosts = vec![];
                for row in rows {
                    let (id, name, profile, seen) = row?;
                    hosts.push(json!({"host_id":id,"display_name":name,"online":seen>0 && seen>=t-30,"profile":parse::<ConnectionProfile>(serde_json::from_str(&profile).map_err(|_|bad("Perfil almacenado inválido."))?)?}));
                }
                Ok(json!({"hosts":hosts}))
            }
            (&Method::DELETE, ["hosts", host]) => {
                let uid = authenticate(&db, bearer, t)?;
                let id = host_record(&db, uid, host)?;
                db.execute("DELETE FROM cloud_hosts WHERE id=?1", [id])?;
                Ok(json!({"ok":true}))
            }
            (&Method::POST, ["hosts", host, "codes"]) => {
                let uid = authenticate(&db, bearer, t)?;
                let id = host_record(&db, uid, host)?;
                let kind = text(&body, "kind")?;
                if kind != "temp" && kind != "permanent" {
                    return Err(bad("Tipo de código inválido."));
                }
                let tx = db.transaction()?;
                if kind == "permanent" {
                    let old=tx.query_row("SELECT code FROM share_codes WHERE host_record_id=?1 AND kind='permanent' AND revoked=0",[id],|r|r.get::<_,String>(0)).optional()?;
                    if let Some(old) = old {
                        if body.get("regenerate").and_then(Value::as_bool) != Some(true) {
                            return code_info(&tx, &old);
                        }
                        revoke(&tx, &old, t)?;
                    }
                }
                let mut generated = None;
                for attempt in 0..64 {
                    let length = if kind == "permanent" && attempt < 16 {
                        4
                    } else {
                        6
                    };
                    let code: String = (0..length)
                        .map(|_| ALPHABET[OsRng.gen_range(0..ALPHABET.len())] as char)
                        .collect();
                    let expires = (kind == "temp").then_some(t + 900);
                    let max = (kind == "temp").then_some(1i64);
                    if tx.execute("INSERT OR IGNORE INTO share_codes(code,host_record_id,owner_user_id,kind,expires_at,max_uses,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![code,id,uid,kind,expires,max,t])?==1{generated=Some(code);break}
                }
                let code = generated.ok_or_else(|| {
                    ApiError(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "No se pudo generar código.".into(),
                    )
                })?;
                let info = code_info(&tx, &code)?;
                tx.commit()?;
                Ok(info)
            }
            (&Method::GET, ["hosts", host, "codes"]) => {
                let uid = authenticate(&db, bearer, t)?;
                let id = host_record(&db, uid, host)?;
                let mut stmt=db.prepare("SELECT code FROM share_codes WHERE host_record_id=?1 AND revoked=0 AND (expires_at IS NULL OR expires_at>?2) AND (max_uses IS NULL OR uses<max_uses) ORDER BY created_at DESC")?;
                let rows = stmt.query_map(params![id, t], |r| r.get::<_, String>(0))?;
                let mut codes = vec![];
                for row in rows {
                    codes.push(code_info(&db, &row?)?);
                }
                Ok(json!({"codes":codes}))
            }
            (&Method::DELETE, ["codes", code]) => {
                let uid = authenticate(&db, bearer, t)?;
                let code = code.to_ascii_uppercase();
                let tx = db.transaction()?;
                if tx
                    .query_row(
                        "SELECT owner_user_id FROM share_codes WHERE code=?1",
                        [&code],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()?
                    != Some(uid)
                {
                    return Err(missing());
                }
                revoke(&tx, &code, t)?;
                tx.commit()?;
                Ok(json!({"ok":true}))
            }
            (&Method::POST, ["codes", "join"]) => {
                let code = text(&body, "code")?.to_ascii_uppercase();
                let requester = text(&body, "requester_name")?;
                if requester.len() > 128 {
                    return Err(bad("Nombre inválido."));
                }
                let email = if bearer.is_some() {
                    let uid = authenticate(&db, bearer, t)?;
                    Some(
                        db.query_row("SELECT email FROM users WHERE id=?1", [uid], |r| {
                            r.get::<_, String>(0)
                        })?,
                    )
                } else {
                    None
                };
                let tx = db.transaction()?;
                let (host,name)=tx.query_row("SELECT h.id,h.display_name FROM share_codes c JOIN cloud_hosts h ON h.id=c.host_record_id WHERE c.code=?1 AND c.revoked=0 AND (c.expires_at IS NULL OR c.expires_at>?2) AND (c.max_uses IS NULL OR c.uses<c.max_uses) AND h.last_seen_at>=?2-30",params![code,t],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?))).optional()?.ok_or_else(||bad("Código inválido, agotado o Host desconectado."))?;
                let request_id = random_hex(16);
                let poll_secret = random_hex(32);
                tx.execute("INSERT INTO join_requests(id,poll_secret_hash,host_record_id,share_code,requester_name,requester_email,status,created_at,expires_at) VALUES(?1,?2,?3,?4,?5,?6,'pending',?7,?8)",params![request_id,hash(&poll_secret),host,code,requester,email,t,t+60])?;
                tx.commit()?;
                Ok(
                    json!({"request_id":request_id,"poll_secret":poll_secret,"host_name":name,"expires_in_secs":60}),
                )
            }
            (&Method::GET, ["hosts", host, "requests"]) => {
                let uid = authenticate(&db, bearer, t)?;
                let id = host_record(&db, uid, host)?;
                let mut stmt=db.prepare("SELECT id,share_code,requester_name,requester_email,expires_at FROM join_requests WHERE host_record_id=?1 AND status='pending' AND expires_at>?2 ORDER BY created_at")?;
                let rows=stmt.query_map(params![id,t],|r|Ok(json!({"id":r.get::<_,String>(0)?,"code":r.get::<_,String>(1)?,"requester_name":r.get::<_,String>(2)?,"requester_email":r.get::<_,Option<String>>(3)?,"expires_in_secs":r.get::<_,i64>(4)?-t})))?;
                let requests = rows.collect::<Result<Vec<_>, _>>()?;
                Ok(json!({"requests":requests}))
            }
            (&Method::POST, ["requests", id, "decision"]) => {
                let uid = authenticate(&db, bearer, t)?;
                let approved = body
                    .get("approved")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| bad("Decisión inválida."))?;
                let tx = db.transaction()?;
                let (code,status)=tx.query_row("SELECT r.share_code,r.status FROM join_requests r JOIN cloud_hosts h ON h.id=r.host_record_id WHERE r.id=?1 AND h.owner_user_id=?2",params![id,uid],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?.ok_or_else(missing)?;
                if status != "pending" {
                    return Err(ApiError(
                        StatusCode::CONFLICT,
                        "Solicitud resuelta o expirada.".into(),
                    ));
                }
                let new_status = if approved {
                    let rows=tx.execute("UPDATE share_codes SET uses=uses+1 WHERE code=?1 AND revoked=0 AND (expires_at IS NULL OR expires_at>?2) AND (max_uses IS NULL OR uses<max_uses)",params![code,t])?;
                    if rows == 0 {
                        "denied"
                    } else {
                        "approved"
                    }
                } else {
                    "denied"
                };
                tx.execute("UPDATE join_requests SET status=?1,resolved_at=?2 WHERE id=?3 AND status='pending'",params![new_status,t,id])?;
                tx.commit()?;
                Ok(json!({"status":new_status}))
            }
            (&Method::GET, ["requests", id]) => {
                let poll = query
                    .and_then(|q| {
                        q.split('&')
                            .find_map(|part| part.strip_prefix("poll_secret="))
                    })
                    .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    .ok_or_else(unauthorized)?;
                let (status,resolved,profile)=db.query_row("SELECT r.status,r.resolved_at,h.profile_json FROM join_requests r JOIN cloud_hosts h ON h.id=r.host_record_id WHERE r.id=?1 AND r.poll_secret_hash=?2",params![id,hash(poll)],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<i64>>(1)?,r.get::<_,String>(2)?))).optional()?.ok_or_else(unauthorized)?;
                if status == "approved" && resolved.is_some_and(|r| t - r <= 30) {
                    let profile: ConnectionProfile =
                        serde_json::from_str(&profile).map_err(|_| bad("Perfil inválido."))?;
                    Ok(json!({"status":"approved","profile":profile}))
                } else if status == "approved" {
                    Ok(json!({"status":"expired"}))
                } else {
                    Ok(json!({"status":status}))
                }
            }
            _ => Err(missing()),
        }
    }
}
fn user(db: &Connection, id: i64) -> ApiResult {
    db.query_row("SELECT id,email,display_name,created_at FROM users WHERE id=?1",[id],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"email":r.get::<_,String>(1)?,"display_name":r.get::<_,String>(2)?,"created_at":r.get::<_,i64>(3)?}))).optional()?.ok_or_else(unauthorized)
}
fn session(db: &Connection, id: i64, device: &str, t: i64) -> ApiResult {
    let token = random_hex(32);
    db.execute("DELETE FROM sessions WHERE expires_at<=?1", [t])?;
    db.execute("INSERT INTO sessions(token_hash,user_id,device_name,created_at,expires_at) VALUES(?1,?2,?3,?4,?5)",params![hash(&token),id,device,t,t+SESSION_TTL])?;
    Ok(json!({"token":token,"user":user(db,id)?}))
}
fn authenticate(db: &Connection, bearer: Option<&str>, t: i64) -> Result<i64, ApiError> {
    let token = bearer.filter(|s| s.len() == 64).ok_or_else(unauthorized)?;
    db.query_row(
        "SELECT user_id FROM sessions WHERE token_hash=?1 AND expires_at>?2",
        params![hash(token), t],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(unauthorized)
}
fn host_record(db: &Connection, uid: i64, host: &str) -> Result<i64, ApiError> {
    db.query_row(
        "SELECT id FROM cloud_hosts WHERE owner_user_id=?1 AND host_id=?2",
        params![uid, host],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(missing)
}
fn code_info(db: &Connection, code: &str) -> ApiResult {
    db.query_row("SELECT code,kind,expires_at,max_uses,uses FROM share_codes WHERE code=?1",[code],|r|Ok(json!({"code":r.get::<_,String>(0)?,"kind":r.get::<_,String>(1)?,"expires_at":r.get::<_,Option<i64>>(2)?,"max_uses":r.get::<_,Option<i64>>(3)?,"uses":r.get::<_,i64>(4)?}))).optional()?.ok_or_else(missing)
}
fn revoke(db: &Connection, code: &str, t: i64) -> Result<(), ApiError> {
    db.execute("UPDATE share_codes SET revoked=1 WHERE code=?1", [code])?;
    db.execute("UPDATE join_requests SET status='denied',resolved_at=?2 WHERE share_code=?1 AND status IN ('pending','approved')",params![code,t])?;
    Ok(())
}
async fn http(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    bytes: Bytes,
) -> Response {
    if bytes.len() > 128 * 1024 {
        return bad("Solicitud demasiado grande.").into_response();
    }
    let body = if bytes.is_empty() {
        json!({})
    } else {
        match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => return bad("JSON inválido.").into_response(),
        }
    };
    let bearer = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::to_owned);
    // Caddy is on loopback and overwrites this header. Remote callers cannot supply a trusted IP.
    let ip = if peer.ip().is_loopback() {
        headers
            .get("x-real-ip")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
            .unwrap_or(peer.ip())
    } else {
        peer.ip()
    };
    match tokio::task::spawn_blocking(move || {
        app.dispatch(
            &method,
            uri.path(),
            uri.query(),
            bearer.as_deref(),
            body,
            ip,
        )
    })
    .await
    {
        Ok(Ok(value)) => (
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(value),
        )
            .into_response(),
        Ok(Err(error)) => error.into_response(),
        Err(_) => {
            ApiError(StatusCode::INTERNAL_SERVER_ERROR, "Error interno.".into()).into_response()
        }
    }
}
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let option = |key: &str| args.windows(2).find(|p| p[0] == key).map(|p| p[1].as_str());
    let bind = option("--bind").unwrap_or("127.0.0.1:38820");
    let path = option("--db").unwrap_or("vikingo-cloud.db");
    let vps = option("--default-vps")
        .map(normalize_vps_addr)
        .transpose()?
        .unwrap_or_default();
    let secret = option("--default-vps-secret")
        .map(str::to_owned)
        .or_else(|| std::env::var("VPS_SECRET").ok())
        .unwrap_or_default();
    let app = App::new(Connection::open(path)?, vps, secret)?;
    let listener = tokio::net::TcpListener::bind(bind).await?;
    println!(
        "[cloud] listening on {} version=2.2.0",
        listener.local_addr()?
    );
    let router = Router::new().fallback(any(http)).with_state(app);
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn request(
        app: &App,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Value,
    ) -> ApiResult {
        let (path, query) = path
            .split_once('?')
            .map_or((path, None), |(p, q)| (p, Some(q)));
        app.dispatch(
            &method,
            path,
            query,
            token,
            body,
            "127.0.0.1".parse().unwrap(),
        )
    }
    fn setup() -> (App, String) {
        let app = App::new(Connection::open_in_memory().unwrap(), "".into(), "".into()).unwrap();
        let auth = request(
            &app,
            Method::POST,
            "/api/v1/auth/register",
            None,
            json!({"email":"test@example.org","password":"clave-test-123","display_name":"Test"}),
        )
        .unwrap();
        (app, auth["token"].as_str().unwrap().into())
    }
    #[test]
    fn defaults_offline_and_delete() {
        let (mut app, token) = setup();
        app.default_vps = "127.0.0.1:38810".into();
        app.default_secret = "test-secret".into();
        let login = request(
            &app,
            Method::POST,
            "/api/v1/auth/login",
            None,
            json!({"email":"test@example.org","password":"clave-test-123"}),
        )
        .unwrap();
        let profile = ConnectionProfile {
            host_id: "pc".into(),
            token: "private-psk".into(),
            ..Default::default()
        };
        let published = request(
            &app,
            Method::PUT,
            "/api/v1/hosts",
            Some(&token),
            json!({"profile":profile,"online":false}),
        )
        .unwrap();
        for value in [
            login,
            published.clone(),
            request(
                &app,
                Method::GET,
                "/api/v1/auth/me",
                Some(&token),
                json!({}),
            )
            .unwrap(),
        ] {
            assert_eq!(value["default_vps"], app.default_vps);
            assert_eq!(value["default_vps_secret"], app.default_secret);
        }
        assert_eq!(published["vps"], app.default_vps);
        assert_eq!(published["vps_secret"], app.default_secret);
        let hosts = request(&app, Method::GET, "/api/v1/hosts", Some(&token), json!({})).unwrap();
        assert_eq!(hosts["hosts"][0]["online"], false);
        assert_eq!(
            request(
                &app,
                Method::DELETE,
                "/api/v1/hosts/pc",
                Some(&token),
                json!({})
            )
            .unwrap(),
            json!({"ok":true})
        );
        assert_eq!(
            request(&app, Method::GET, "/api/v1/hosts", Some(&token), json!({})).unwrap()["hosts"],
            json!([])
        );
    }
    #[test]
    fn register_login_hash_and_logout() {
        let (app, token) = setup();
        let db = app.db.lock().unwrap();
        let stored: String = db
            .query_row("SELECT password_hash FROM users", [], |r| r.get(0))
            .unwrap();
        assert!(stored.starts_with("$argon2id$"));
        let session_hash: String = db
            .query_row("SELECT token_hash FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(hash(&token), session_hash);
        drop(db);
        assert!(request(
            &app,
            Method::POST,
            "/api/v1/auth/login",
            None,
            json!({"email":"TEST@example.org","password":"clave-test-123","device_name":"pc"})
        )
        .is_ok());
        assert!(request(
            &app,
            Method::POST,
            "/api/v1/auth/login",
            None,
            json!({"email":"test@example.org","password":"wrong"})
        )
        .is_err());
        request(
            &app,
            Method::POST,
            "/api/v1/auth/logout",
            Some(&token),
            json!({}),
        )
        .unwrap();
        assert!(request(
            &app,
            Method::GET,
            "/api/v1/auth/me",
            Some(&token),
            json!({})
        )
        .is_err());
    }
    #[test]
    fn host_codes_approval_denial_and_revocation() {
        let (app, token) = setup();
        let p = ConnectionProfile {
            host_id: "pc".into(),
            token: "private-psk".into(),
            vps: "127.0.0.1:38810".into(),
            vps_secret: "private-vps".into(),
            ..Default::default()
        };
        request(&app, Method::PUT, "/api/v1/hosts", Some(&token), json!(p)).unwrap();
        let hosts = request(&app, Method::GET, "/api/v1/hosts", Some(&token), json!({})).unwrap();
        assert_eq!(hosts["hosts"][0]["profile"]["token"], "private-psk");
        assert_eq!(hosts["hosts"][0]["online"], true);
        let permanent = request(
            &app,
            Method::POST,
            "/api/v1/hosts/pc/codes",
            Some(&token),
            json!({"kind":"permanent"}),
        )
        .unwrap();
        let code = permanent["code"].as_str().unwrap();
        assert_eq!(code.len(), 4);
        let temp = request(
            &app,
            Method::POST,
            "/api/v1/hosts/pc/codes",
            Some(&token),
            json!({"kind":"temp"}),
        )
        .unwrap();
        let temp = temp["code"].as_str().unwrap();
        assert_eq!(temp.len(), 6);
        let join = request(
            &app,
            Method::POST,
            "/api/v1/codes/join",
            None,
            json!({"code":temp,"requester_name":"guest"}),
        )
        .unwrap();
        assert!(!join.to_string().contains("private"));
        let id = join["request_id"].as_str().unwrap();
        let secret = join["poll_secret"].as_str().unwrap();
        let path = format!("/api/v1/requests/{id}?poll_secret={secret}");
        assert_eq!(
            request(&app, Method::GET, &path, None, json!({})).unwrap(),
            json!({"status":"pending"})
        );
        assert!(request(
            &app,
            Method::GET,
            &format!("/api/v1/requests/{id}?poll_secret={}", random_hex(32)),
            None,
            json!({})
        )
        .is_err());
        let other = request(
            &app,
            Method::POST,
            "/api/v1/auth/register",
            None,
            json!({"email":"other@example.org","password":"clave-test-456","display_name":"Other"}),
        )
        .unwrap();
        let other = other["token"].as_str().unwrap();
        assert!(request(
            &app,
            Method::POST,
            &format!("/api/v1/requests/{id}/decision"),
            Some(other),
            json!({"approved":true})
        )
        .is_err());
        request(
            &app,
            Method::POST,
            &format!("/api/v1/requests/{id}/decision"),
            Some(&token),
            json!({"approved":true}),
        )
        .unwrap();
        let approved = request(&app, Method::GET, &path, None, json!({})).unwrap();
        assert_eq!(approved["profile"]["token"], "private-psk");
        assert!(request(
            &app,
            Method::POST,
            "/api/v1/codes/join",
            None,
            json!({"code":temp,"requester_name":"guest"})
        )
        .is_err());
        let join = request(
            &app,
            Method::POST,
            "/api/v1/codes/join",
            None,
            json!({"code":code,"requester_name":"guest"}),
        )
        .unwrap();
        let id = join["request_id"].as_str().unwrap();
        request(
            &app,
            Method::POST,
            &format!("/api/v1/requests/{id}/decision"),
            Some(&token),
            json!({"approved":false}),
        )
        .unwrap();
        let denied = request(
            &app,
            Method::GET,
            &format!(
                "/api/v1/requests/{id}?poll_secret={}",
                join["poll_secret"].as_str().unwrap()
            ),
            None,
            json!({}),
        )
        .unwrap();
        assert_eq!(denied, json!({"status":"denied"}));
        request(
            &app,
            Method::DELETE,
            &format!("/api/v1/codes/{code}"),
            Some(&token),
            json!({}),
        )
        .unwrap();
        assert!(request(
            &app,
            Method::POST,
            "/api/v1/codes/join",
            None,
            json!({"code":code,"requester_name":"guest"})
        )
        .is_err());
    }
    #[test]
    fn rate_limit() {
        let app = App::new(Connection::open_in_memory().unwrap(), "".into(), "".into()).unwrap();
        let ip = "127.0.0.1".parse().unwrap();
        for _ in 0..20 {
            assert!(app.rate(ip).is_ok())
        }
        assert_eq!(app.rate(ip).unwrap_err().0, StatusCode::TOO_MANY_REQUESTS);
    }
}
