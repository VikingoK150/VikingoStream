use std::{collections::BTreeMap, fs, io, path::Path};
#[derive(Default)]
pub struct Ini {
    values: BTreeMap<String, String>,
}
impl Ini {
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(content) => Ok(Self::parse(&content)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
    fn parse(content: &str) -> Self {
        let mut ini = Self::default();
        for line in content.lines() {
            let line = line.trim();
            if line.starts_with('#') || line.starts_with(';') || line.starts_with('[') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                ini.set(key.trim(), value.trim());
            }
        }
        ini
    }
    pub fn get<'a>(&'a self, key: &str, default: &'a str) -> &'a str {
        self.values.get(key).map(String::as_str).unwrap_or(default)
    }
    pub fn set(&mut self, key: &str, value: &str) {
        self.values
            .insert(key.into(), value.replace(['\r', '\n'], ""));
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut content = String::from("[VikingoStream]\n");
        for (key, value) in &self.values {
            content.push_str(&format!("{key}={value}\n"));
        }
        fs::write(path, content)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AspectRect {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}
pub fn fit_aspect(w: u32, h: u32, fw: u32, fh: u32) -> AspectRect {
    let (fw, fh) = if fw == 0 || fh == 0 {
        (16, 9)
    } else {
        (fw, fh)
    };
    let (width, height) = if w as u64 * fh as u64 > h as u64 * fw as u64 {
        ((h as u64 * fw as u64 / fh as u64) as u32, h)
    } else {
        (w, (w as u64 * fh as u64 / fw as u64) as u32)
    };
    AspectRect {
        left: (w - width) / 2,
        top: (h - height) / 2,
        width,
        height,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ini_read_write() {
        let path =
            std::env::temp_dir().join(format!("vikingo-ini-test-{}.ini", std::process::id()));
        let mut ini = Ini::default();
        ini.set("host", "192.168.0.150");
        ini.set("token", "a=b");
        ini.save(&path).unwrap();
        let loaded = Ini::load(&path).unwrap();
        assert_eq!(loaded.get("host", ""), "192.168.0.150");
        assert_eq!(loaded.get("token", ""), "a=b");
        assert_eq!(loaded.get("fps", "60"), "60");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn dynamic_aspect() {
        assert_eq!(
            fit_aspect(1600, 900, 1024, 768),
            AspectRect {
                left: 200,
                top: 0,
                width: 1200,
                height: 900
            }
        );
        assert_eq!(
            fit_aspect(1000, 1000, 1920, 1080),
            AspectRect {
                left: 0,
                top: 219,
                width: 1000,
                height: 562
            }
        );
        assert_eq!(fit_aspect(1280, 720, 0, 0).width, 1280);
    }
}
