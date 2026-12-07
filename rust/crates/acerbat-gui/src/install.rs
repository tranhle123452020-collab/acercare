//! Cầu nối mỏng: app dùng các hàm trong `acerbat_core::deploy`.

use std::path::PathBuf;

use anyhow::Result;

#[allow(dead_code)]
pub fn install() -> Result<PathBuf> {
    acerbat_core::deploy::install_self(env!("CARGO_PKG_VERSION"))
}

pub fn uninstall() -> Result<()> {
    acerbat_core::deploy::uninstall()
}

#[allow(dead_code)]
pub fn set_task(enabled: bool) -> Result<()> {
    acerbat_core::deploy::set_task(enabled)
}

/// Chế độ `--apply`: chạy bởi task SYSTEM sau khi đăng nhập, không giao diện.
pub fn headless_apply() {
    use std::io::Write;

    let log_file = acerbat_core::deploy::data_dir().join("acercare.log");
    let log = |msg: &str| {
        let line = format!(
            "[{}] {}\n",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            msg
        );
        let _ = std::fs::create_dir_all(acerbat_core::deploy::data_dir());
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_file)
        {
            let _ = f.write_all(line.as_bytes());
        }
    };

    let state = acerbat_core::policy::load();
    if state.health_mode.is_none() && state.calibration.is_none() {
        return;
    }

    let backend = match acerbat_core::Backend::open(state.profile_or_default()) {
        Ok(b) => b,
        Err(e) => {
            log(&format!("không mở được WMI: {e:#}"));
            return;
        }
    };

    match acerbat_core::policy::reconcile(&backend, &state) {
        Ok(r) if r.changed.is_empty() => {}
        Ok(r) => log(&format!("đã áp: {}", r.changed.join(", "))),
        Err(e) => log(&format!("áp thất bại: {e:#}")),
    }
}
