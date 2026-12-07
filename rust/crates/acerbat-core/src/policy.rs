//! Tầng chính sách: ghi nhớ "trạng thái mong muốn" và áp lại sau reboot.
//!
//! Đây là phần thay thế đúng chức năng của ACCBackground: firmware đã giữ
//! giới hạn sạc trong EC/NVRAM, nhưng một số model bị reset khi mất điện,
//! khi update BIOS, hoặc khi pin được tháo. Vì vậy ta lưu ý định và đối
//! chiếu lại mỗi lần khởi động.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::model::{Capabilities, FeatureState};
use crate::wmi::{Backend, HwProfile};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DesiredState {
    /// None = không can thiệp (để firmware tự quyết).
    pub health_mode: Option<bool>,
    pub calibration: Option<bool>,
    /// Ghi đè bản đồ phần cứng nếu model khác.
    pub profile: Option<HwProfile>,
    /// Unix seconds, 0 = chưa từng áp.
    pub updated_at_unix: u64,
}

impl DesiredState {
    pub fn profile_or_default(&self) -> HwProfile {
        self.profile.clone().unwrap_or_default()
    }

    pub fn touch(&mut self) {
        self.updated_at_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
    }
}

pub fn state_dir() -> PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    PathBuf::from(base).join("acerbat")
}

pub fn state_path() -> PathBuf {
    state_dir().join("state.json")
}

pub fn load() -> DesiredState {
    fs::read_to_string(state_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(state: &DesiredState) -> Result<()> {
    let dir = state_dir();
    fs::create_dir_all(&dir).with_context(|| format!("không tạo được {}", dir.display()))?;
    let json = serde_json::to_string_pretty(state)?;
    // Ghi nguyên tử: tránh file cụt nếu mất điện giữa chừng.
    let tmp = dir.join("state.json.tmp");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, state_path())?;
    Ok(())
}

#[derive(Debug, Default)]
pub struct ReconcileReport {
    pub before: Option<Capabilities>,
    pub after: Option<Capabilities>,
    pub changed: Vec<String>,
}

/// Áp trạng thái mong muốn, nhưng CHỈ ghi xuống EC khi thực sự lệch.
/// Mỗi lần ghi EC là một lần rủi ro -> giảm số lần ghi là tăng độ bền.
pub fn reconcile(backend: &Backend, desired: &DesiredState) -> Result<ReconcileReport> {
    let mut report = ReconcileReport::default();

    let before = backend.status()?;
    report.before = Some(before);

    if let Some(want) = desired.health_mode {
        if before.health_mode == FeatureState::Unsupported {
            anyhow::bail!("firmware không hỗ trợ health mode (uFunctionList = 0x{:02X})", before.function_list);
        }
        if before.health_mode.is_on() != want {
            backend.set_health_mode(want)?;
            report.changed.push(format!("health_mode -> {want}"));
        }
    }

    if let Some(want) = desired.calibration {
        if before.calibration == FeatureState::Unsupported {
            anyhow::bail!("firmware không hỗ trợ calibration");
        }
        if before.calibration.is_on() != want {
            backend.set_calibration(want)?;
            report.changed.push(format!("calibration -> {want}"));
        }
    }

    // Đọc lại để xác nhận — đây là bước ACC hay bỏ qua.
    report.after = Some(backend.status()?);
    Ok(report)
}
