//! Sinh `payload.rs` (nội dung app nhúng) + nhúng manifest Administrator.

use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc() -> Option<PathBuf> {
    let base = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&base)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    for dir in versions.iter().rev() {
        let rc = dir.join("x64").join("rc.exe");
        if rc.exists() {
            return Some(rc);
        }
    }
    None
}

fn main() {
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let payload = Path::new("payload").join("AcerCare.exe");

    println!("cargo:rerun-if-changed=payload/AcerCare.exe");
    println!("cargo:rerun-if-changed=app.manifest");

    // ---- payload
    let gen = out_dir.join("payload.rs");
    if payload.exists() {
        let abs = std::fs::canonicalize(&payload).expect("payload");
        let code = format!(
            "pub static PAYLOAD: &[u8] = include_bytes!(r\"{}\");\npub const HAS_PAYLOAD: bool = true;\n",
            abs.display()
        );
        std::fs::write(&gen, code).expect("ghi payload.rs");
    } else {
        std::fs::write(
            &gen,
            "pub static PAYLOAD: &[u8] = &[];\npub const HAS_PAYLOAD: bool = false;\n",
        )
        .expect("ghi payload.rs");
        println!("cargo:warning=payload/AcerCare.exe chua co - chay build.ps1 de tao bo cai day du");
    }

    // ---- manifest
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let Ok(manifest) = std::fs::canonicalize("app.manifest") else {
        return;
    };
    let escaped = manifest.to_string_lossy().replace('\\', "\\\\");
    let rc_src = out_dir.join("setup.rc");
    if std::fs::write(&rc_src, format!("1 24 \"{escaped}\"\n")).is_err() {
        return;
    }
    let Some(rc_exe) = find_rc() else {
        println!("cargo:warning=khong tim thay rc.exe - manifest khong duoc nhung");
        return;
    };
    let res = out_dir.join("setup.res");
    let ok = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res)
        .arg(&rc_src)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if ok && res.exists() {
        println!("cargo:rustc-link-arg={}", res.display());
    }
}
