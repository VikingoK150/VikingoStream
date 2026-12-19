use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

pub fn normalize_vps_addr(input: &str) -> Result<String, String> {
    let input = input.trim();
    let lower = input.to_ascii_lowercase();
    let stripped = ["udp://", "http://", "https://"]
        .iter()
        .find(|scheme| lower.starts_with(**scheme))
        .map_or(input, |scheme| &input[scheme.len()..]);
    let stripped = stripped.trim();
    let (host, port) = match stripped.split_once(':') {
        Some((host, port)) => (
            host.trim(),
            port.trim()
                .parse::<u16>()
                .ok()
                .filter(|p| *p > 0)
                .ok_or("Puerto VPS inválido (1–65535).")?,
        ),
        None => (stripped, 38810),
    };
    if host.is_empty()
        || host.len() > 253
        || host.split('.').any(|part| {
            part.is_empty()
                || part.len() > 63
                || part.starts_with('-')
                || part.ends_with('-')
                || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err("Dirección VPS inválida. Introduce una IPv4 o un dominio.".into());
    }
    if host.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && host.parse::<std::net::Ipv4Addr>().is_err()
    {
        return Err("Dirección IPv4 del VPS inválida.".into());
    }
    Ok(format!("{host}:{port}"))
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConnectionProfile {
    pub name: String,
    pub lan_ip: String,
    pub lan_port: u16,
    pub vps: String,
    pub host_id: String,
    pub vps_secret: String,
    pub token: String,
    pub resolution: String,
    pub codec: String,
    pub fps: u8,
    pub bitrate: u8,
    pub vsync: bool,
    pub audio: bool,
    pub input: bool,
    pub gamepad: bool,
    pub clipboard: bool,
    pub immersion: bool,
    pub adaptive: bool,
    pub min_bitrate: u8,
    pub mic: bool,
    pub mic_device: String,
}
impl Default for ConnectionProfile {
    fn default() -> Self {
        Self {
            name: "Mi PC".into(),
            lan_ip: "192.168.0.150".into(),
            lan_port: 38800,
            vps: String::new(),
            host_id: String::new(),
            vps_secret: String::new(),
            token: "vikingo-lan".into(),
            resolution: "1080p".into(),
            codec: "h264".into(),
            fps: 60,
            bitrate: 35,
            vsync: true,
            audio: true,
            input: true,
            gamepad: true,
            clipboard: true,
            immersion: false,
            adaptive: false,
            min_bitrate: 20,
            mic: false,
            mic_device: String::new(),
        }
    }
}
pub fn quality_presets() -> [(&'static str, ConnectionProfile); 3] {
    let make = |resolution: &str, bitrate: u8, adaptive: bool, min_bitrate: u8| ConnectionProfile {
        resolution: resolution.into(),
        bitrate,
        adaptive,
        min_bitrate,
        ..Default::default()
    };
    [
        ("LAN Ultra", make("1080p", 35, false, 35)),
        ("Wi-Fi Remoto", make("1080p", 18, false, 18)),
        ("Datos Móviles 4G", make("720p", 8, true, 5)),
    ]
}
impl ConnectionProfile {
    pub fn validated(mut self) -> Result<Self, String> {
        self.name = self.name.trim().into();
        self.lan_ip = self.lan_ip.trim().into();
        self.host_id = self.host_id.trim().into();
        if self.name.is_empty() || self.name.len() > 128 {
            return Err("Nombre del perfil inválido.".into());
        }
        if self.token.is_empty()
            || self.token.len() > 512
            || self.vps_secret.len() > 512
            || self.host_id.len() > 128
        {
            return Err("Token, secreto o ID inválido.".into());
        }
        if self.lan_port == 0
            || !matches!(self.fps, 30 | 60 | 120)
            || !matches!(self.resolution.as_str(), "1080p" | "720p")
            || !matches!(self.codec.as_str(), "h264" | "hevc")
            || self.bitrate == 0
            || self.adaptive && (self.min_bitrate == 0 || self.min_bitrate > self.bitrate)
        {
            return Err("Puerto, FPS o bitrate inválido.".into());
        }
        if self.vps.trim().is_empty() {
            self.vps.clear();
            self.lan_ip
                .parse::<std::net::Ipv4Addr>()
                .map_err(|_| "IP LAN inválida.")?;
        } else {
            self.vps = normalize_vps_addr(&self.vps)?;
            if self.host_id.is_empty() {
                return Err("Introduce el ID del Host.".into());
            }
        }
        Ok(self)
    }
    pub fn to_file(&self, path: &Path) -> io::Result<()> {
        let profile = self.clone().validated().map_err(io::Error::other)?;
        fs::write(
            path,
            serde_json::to_vec_pretty(&profile).map_err(io::Error::other)?,
        )
    }
    pub fn from_file(path: &Path) -> io::Result<Self> {
        if fs::metadata(path)?.len() > 32 * 1024 {
            return Err(io::Error::other("Perfil demasiado grande."));
        }
        let profile: Self = serde_json::from_slice(&fs::read(path)?).map_err(io::Error::other)?;
        profile.validated().map_err(io::Error::other)
    }
    pub fn to_link(&self) -> Result<String, String> {
        let profile = self.clone().validated()?;
        let bytes = serde_json::to_vec(&profile).map_err(|e| e.to_string())?;
        Ok(format!("vikingo://v1/{}", URL_SAFE_NO_PAD.encode(bytes)))
    }
    pub fn from_link(link: &str) -> Result<Self, String> {
        let payload = link
            .trim()
            .strip_prefix("vikingo://v1/")
            .ok_or("Enlace vikingo:// inválido.")?;
        if payload.len() > 44 * 1024 {
            return Err("Enlace demasiado grande.".into());
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(payload)
            .map_err(|_| "Enlace vikingo:// inválido.")?;
        let profile: Self = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        profile.validated()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalize_vps_addr_formats() {
        assert_eq!(
            normalize_vps_addr("217.216.66.240").unwrap(),
            "217.216.66.240:38810"
        );
        assert_eq!(
            normalize_vps_addr("  udp://127.0.0.1 : 38811  ").unwrap(),
            "127.0.0.1:38811"
        );
        assert_eq!(
            normalize_vps_addr("https://stream.vikingonet.com").unwrap(),
            "stream.vikingonet.com:38810"
        );
        for bad in [
            "",
            "127.0.0.1:abc",
            "domain:65536",
            "domain:0",
            "http://host/path",
            "999.1.1.1",
        ] {
            assert!(normalize_vps_addr(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn profile_file_roundtrip() {
        let profile = ConnectionProfile {
            name: "PC Casa".into(),
            vps: "127.0.0.1:38810".into(),
            host_id: "pc-casa".into(),
            vps_secret: "prueba".into(),
            ..Default::default()
        };
        let file =
            std::env::temp_dir().join(format!("vikingo-profile-{}.vikingo", std::process::id()));
        profile.to_file(&file).unwrap();
        assert_eq!(ConnectionProfile::from_file(&file).unwrap(), profile);
        fs::remove_file(file).unwrap();
    }
    #[test]
    fn profile_link_roundtrip() {
        let profile = ConnectionProfile {
            name: "PC Oficina".into(),
            token: "clave á + /".into(),
            ..Default::default()
        };
        let link = profile.to_link().unwrap();
        assert!(link.starts_with("vikingo://v1/"));
        assert_eq!(ConnectionProfile::from_link(&link).unwrap(), profile);
        assert!(ConnectionProfile::from_link("vikingo://v1/invalid").is_err());
    }
}

#[test]
fn old_profile_and_quality_modes() {
    let p: ConnectionProfile = serde_json::from_str("{}").unwrap();
    assert_eq!(p.resolution, "1080p");
    assert_eq!(p.codec, "h264");
    assert_eq!(p.fps, 60);
    assert!(!p.adaptive);
    let mobile = ConnectionProfile {
        resolution: "720p".into(),
        bitrate: 8,
        min_bitrate: 5,
        adaptive: true,
        ..p.clone()
    };
    assert!(mobile.validated().is_ok());
    assert!(ConnectionProfile {
        fps: 120,
        ..p.clone()
    }
    .validated()
    .is_ok());
    assert!(ConnectionProfile { fps: 90, ..p }.validated().is_err());
}

#[test]
fn quality_presets_match_product() {
    let presets = quality_presets();
    for (_, p) in &presets {
        assert_eq!(p.fps, 60);
        assert_eq!(p.codec, "h264");
        assert!(p.clone().validated().is_ok());
    }
    assert_eq!(
        (
            presets[0].0,
            presets[0].1.resolution.as_str(),
            presets[0].1.bitrate,
            presets[0].1.adaptive
        ),
        ("LAN Ultra", "1080p", 35, false)
    );
    assert_eq!(
        (
            presets[1].0,
            presets[1].1.resolution.as_str(),
            presets[1].1.bitrate,
            presets[1].1.adaptive
        ),
        ("Wi-Fi Remoto", "1080p", 18, false)
    );
    assert_eq!(
        (
            presets[2].0,
            presets[2].1.resolution.as_str(),
            presets[2].1.bitrate,
            presets[2].1.adaptive,
            presets[2].1.min_bitrate
        ),
        ("Datos Móviles 4G", "720p", 8, true, 5)
    );
}
