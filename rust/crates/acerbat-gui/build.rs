//! Nhúng manifest (yêu cầu quyền Administrator) vào file .exe.
//!
//! Gọi thẳng `rc.exe` của Windows SDK thay vì dùng crate trung gian — crate
//! `winres` không tìm thấy SDK 10.0.26100 trên máy này và thất bại âm thầm.

use std::path::PathBuf;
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

    // Duyệt từ bản SDK mới nhất xuống
    for dir in versions.iter().rev() {
        let rc = dir.join("x64").join("rc.exe");
        if rc.exists() {
            return Some(rc);
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let manifest = match std::fs::canonicalize("app.manifest") {
        Ok(p) => p,
        Err(_) => {
            println!("cargo:warning=khong thay app.manifest");
            return;
        }
    };

    // Trong file .rc, đường dẫn Windows phải escape dấu \
    let escaped = manifest.to_string_lossy().replace('\\', "\\\\");
    let rc_src = out_dir.join("app.rc");
    if std::fs::write(&rc_src, format!("1 24 \"{escaped}\"\n")).is_err() {
        println!("cargo:warning=khong ghi duoc app.rc");
        return;
    }

    let Some(rc_exe) = find_rc() else {
        println!("cargo:warning=khong tim thay rc.exe trong Windows SDK - manifest se KHONG duoc nhung");
        return;
    };

    let res = out_dir.join("app.res");
    let ok = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res)
        .arg(&rc_src)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);

    if ok && res.exists() {
        // Link file .res như một object
        println!("cargo:rustc-link-arg={}", res.display());
    } else {
        println!("cargo:warning=rc.exe that bai, manifest khong duoc nhung");
    }
}
