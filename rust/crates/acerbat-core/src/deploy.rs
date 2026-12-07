//! Cài đặt / gỡ cài đặt dùng chung cho app và bộ setup.
//!
//! Không gọi `reg.exe` (dễ bị blacklist/AV chặn) — ghi registry bằng API.

use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use anyhow::{bail, Context, Result};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const APP_DIR: &str = r"C:\Program Files\AcerCare";
pub const TASK_PATH: &str = r"\AcerCare\";
pub const TASK_NAME: &str = "apply";
pub const EXE_NAME: &str = "AcerCare.exe";

pub fn app_dir() -> PathBuf {
    PathBuf::from(APP_DIR)
}

pub fn installed_exe() -> PathBuf {
    app_dir().join(EXE_NAME)
}

pub fn is_installed() -> bool {
    std::env::current_exe()
        .map(|p| p == installed_exe())
        .unwrap_or(false)
}

pub fn shortcut_path() -> PathBuf {
    PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into()))
        .join(r"Microsoft\Windows\Start Menu\Programs\AcerCare.lnk")
}

pub fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into()))
        .join("acerbat")
}

/// Chạy lệnh ẩn cửa sổ console.
pub fn run(program: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .with_context(|| format!("không chạy được {program}"))?;

    let text = String::from_utf8_lossy(&out.stdout).to_string();
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        bail!(
            "{program} thất bại ({}): {}{}",
            out.status.code().unwrap_or(-1),
            text.trim(),
            err.trim()
        );
    }
    Ok(text)
}

// ------------------------------------------------------------------ task

pub fn task_exists() -> bool {
    Command::new("schtasks")
        .args(["/Query", "/TN", &format!(r"{TASK_PATH}{TASK_NAME}")])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn set_task(enabled: bool) -> Result<()> {
    let exe = installed_exe();
    if !exe.exists() {
        bail!("phải cài đặt trước khi bật tự động");
    }

    if enabled {
        let tr = format!("\"{}\" --apply", exe.display());
        run(
            "schtasks",
            &[
                "/Create",
                "/TN",
                &format!(r"{TASK_PATH}{TASK_NAME}"),
                "/TR",
                &tr,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/RU",
                "SYSTEM",
                "/F",
            ],
        )?;
    } else {
        let _ = run(
            "schtasks",
            &["/Delete", "/TN", &format!(r"{TASK_PATH}{TASK_NAME}"), "/F"],
        );
    }
    Ok(())
}

// --------------------------------------------------------------- registry

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn reg_set_strings(key_path: &str, pairs: &[(&str, &str)]) -> Result<()> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_WRITE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    unsafe {
        let mut hkey = HKEY::default();
        let sub = wide(key_path);
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(sub.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .map_err(|e| anyhow::anyhow!("RegCreateKeyExW 0x{:08X}", e.code().0 as u32))?;

        for (name, value) in pairs {
            let n = wide(name);
            let v = wide(value);
            let bytes = std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2);
            RegSetValueExW(hkey, PCWSTR(n.as_ptr()), 0, REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| anyhow::anyhow!("RegSetValueExW 0x{:08X}", e.code().0 as u32))?;
        }

        let _ = RegCloseKey(hkey);
    }
    Ok(())
}

pub fn reg_delete_tree(key_path: &str) {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegDeleteTreeW, HKEY_LOCAL_MACHINE};
    unsafe {
        let sub = wide(key_path);
        let _ = RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(sub.as_ptr()));
    }
}

fn uninstall_key() -> &'static str {
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\AcerCare"
}

fn create_shortcut(exe: &Path) -> Result<()> {
    let lnk = shortcut_path();
    if let Some(parent) = lnk.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ps = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.Description='AcerCare';$s.Save()",
        lnk.display(),
        exe.display(),
        app_dir().display()
    );
    run("powershell", &["-NoProfile", "-Command", &ps])?;
    Ok(())
}

/// Ghi file thực thi + shortcut + mục trong Apps & Features.
pub fn install_from(bytes: &[u8], version: &str) -> Result<PathBuf> {
    let dst = installed_exe();
    std::fs::create_dir_all(app_dir())
        .with_context(|| format!("không tạo được {}", app_dir().display()))?;

    std::fs::write(&dst, bytes).with_context(|| format!("không ghi được {}", dst.display()))?;

    let _ = create_shortcut(&dst);

    let uninst = format!("\"{}\" --uninstall", dst.display());
    reg_set_strings(
        uninstall_key(),
        &[
            ("DisplayName", "AcerCare"),
            ("DisplayVersion", version),
            ("Publisher", "acerbat"),
            ("UninstallString", &uninst),
            ("InstallLocation", APP_DIR),
            ("NoModify", "1"),
            ("NoRepair", "1"),
        ],
    )?;

    Ok(dst)
}

/// Cài từ chính file đang chạy (dùng cho nút "Cài đặt" trong app).
pub fn install_self(version: &str) -> Result<PathBuf> {
    let src = std::env::current_exe().context("không lấy được đường dẫn exe")?;
    if src == installed_exe() {
        return Ok(src);
    }
    let bytes = std::fs::read(&src).context("không đọc được chính file exe")?;
    install_from(&bytes, version)
}

pub fn uninstall() -> Result<()> {
    let _ = set_task(false);
    let _ = std::fs::remove_file(shortcut_path());
    reg_delete_tree(uninstall_key());

    let dir = app_dir();
    if dir.exists() {
        let _ = Command::new("cmd")
            .args([
                "/C",
                "timeout",
                "/t",
                "2",
                ">nul",
                "&",
                "rmdir",
                "/S",
                "/Q",
                &format!("\"{}\"", dir.display()),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    Ok(())
}

/// Mở app đã cài (dùng ShellExecute để tôn trọng manifest/UAC).
pub fn launch_installed() {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let exe = installed_exe();
    if !exe.exists() {
        return;
    }
    unsafe {
        let s = HSTRING::from(exe.to_string_lossy().as_ref());
        ShellExecuteW(
            None,
            windows::core::w!("open"),
            &s,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}
