use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=vikingostream.rc");
    println!("cargo:rerun-if-changed=vikingostream.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let res = out_dir.join("vikingostream.res");
    let rc = find_rc().unwrap_or_else(|| PathBuf::from("rc.exe"));
    let status = Command::new(&rc)
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg("vikingostream.rc")
        .status()
        .expect("failed to run rc.exe");
    assert!(status.success(), "rc.exe failed");
    println!("cargo:rustc-link-arg-bins={}", res.display());
}

fn find_rc() -> Option<PathBuf> {
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut best: Option<PathBuf> = None;
    for entry in std::fs::read_dir(kits).ok()?.flatten() {
        let candidate = entry.path().join("x64").join("rc.exe");
        if candidate.is_file() {
            best = Some(candidate);
        }
    }
    best
}
