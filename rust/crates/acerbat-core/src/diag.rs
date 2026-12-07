//! Chẩn đoán sức khoẻ hệ thống — tất cả dựa trên dữ liệu thật, không mô phỏng.

use crate::model::{Capabilities, FeatureState};
use crate::sysinfo::{problem_devices, DeviceInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    Bad,
    Info,
}

#[derive(Debug, Clone)]
pub struct Check {
    pub title: String,
    pub level: Level,
    pub detail: String,
}

impl Check {
    fn new(title: &str, level: Level, detail: impl Into<String>) -> Self {
        Self {
            title: title.to_string(),
            level,
            detail: detail.into(),
        }
    }
}

/// Chạy toàn bộ kiểm tra. `caps` = khả năng pin (None nếu máy không hỗ trợ).
pub fn run(info: &DeviceInfo, caps: Option<&Capabilities>) -> Vec<Check> {
    let mut out = Vec::new();

    // --- Sức khoẻ pin
    match &info.battery {
        Some(b) => match b.health_pct() {
            Some(h) if h >= 80.0 => out.push(Check::new(
                "Pin",
                Level::Ok,
                format!("Sức khoẻ {h:.0}% — còn tốt"),
            )),
            Some(h) if h >= 60.0 => out.push(Check::new(
                "Pin",
                Level::Warn,
                format!("Sức khoẻ {h:.0}% — đã chai đáng kể, nên bật giới hạn sạc"),
            )),
            Some(h) => out.push(Check::new(
                "Pin",
                Level::Bad,
                format!("Sức khoẻ {h:.0}% — pin đã chai nhiều, cân nhắc thay"),
            )),
            None => out.push(Check::new(
                "Pin",
                Level::Info,
                "Không đọc được dung lượng thiết kế của pin",
            )),
        },
        None => out.push(Check::new("Pin", Level::Info, "Máy không có pin")),
    }

    // --- Giới hạn sạc
    if let Some(c) = caps {
        if c.health_mode == FeatureState::Unsupported {
            out.push(Check::new(
                "Giới hạn sạc",
                Level::Info,
                "Firmware không hỗ trợ giới hạn sạc 80%",
            ));
        } else if c.health_mode.is_on() {
            out.push(Check::new("Giới hạn sạc", Level::Ok, "Đang bật (80%)"));
        } else {
            out.push(Check::new(
                "Giới hạn sạc",
                Level::Warn,
                "Đang tắt — bật để giảm hao mòn pin khi cắm sạc thường xuyên",
            ));
        }
    }

    // --- Dung lượng trống
    let low = info
        .disks
        .iter()
        .filter(|d| d.total_gb > 0.0)
        .map(|d| (d, d.free_gb / d.total_gb * 100.0))
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));

    if let Some((d, pct)) = low {
        let name = if d.letter.is_empty() {
            d.model.clone()
        } else {
            d.letter.clone()
        };
        let detail = format!(
            "{} còn {:.1} GB trống ({:.0}%)",
            name, d.free_gb, pct
        );
        let level = if pct < 7.0 {
            Level::Bad
        } else if pct < 15.0 {
            Level::Warn
        } else {
            Level::Ok
        };
        out.push(Check::new("Dung lượng trống", level, detail));
    }

    // --- RAM
    let level = if info.ram_used_pct > 95.0 {
        Level::Bad
    } else if info.ram_used_pct > 85.0 {
        Level::Warn
    } else {
        Level::Ok
    };
    out.push(Check::new(
        "Bộ nhớ RAM",
        level,
        format!(
            "Đang dùng {:.0}% / {:.1} GB",
            info.ram_used_pct, info.ram_total_gb
        ),
    ));

    // --- CPU
    let level = if info.cpu_load > 90 {
        Level::Warn
    } else {
        Level::Ok
    };
    out.push(Check::new(
        "Tải CPU",
        level,
        format!("{}% tại thời điểm đo", info.cpu_load),
    ));

    // --- Driver lỗi
    let problems = problem_devices();
    if problems.is_empty() {
        out.push(Check::new(
            "Driver",
            Level::Ok,
            "Không có thiết bị nào báo lỗi",
        ));
    } else {
        let names: Vec<String> = problems
            .iter()
            .take(3)
            .map(|(n, c)| format!("{n} (mã {c})"))
            .collect();
        out.push(Check::new(
            "Driver",
            Level::Bad,
            format!(
                "{} thiết bị lỗi: {}{}",
                problems.len(),
                names.join(", "),
                if problems.len() > 3 { "…" } else { "" }
            ),
        ));
    }

    // --- Thời gian hoạt động
    let days = info.uptime_secs / 86400;
    if days >= 7 {
        out.push(Check::new(
            "Thời gian hoạt động",
            Level::Warn,
            format!("{days} ngày chưa khởi động lại — nên khởi động lại định kỳ"),
        ));
    } else {
        out.push(Check::new(
            "Thời gian hoạt động",
            Level::Ok,
            format!(
                "{} ngày {} giờ",
                days,
                (info.uptime_secs % 86400) / 3600
            ),
        ));
    }

    out
}

/// Điểm sức khoẻ tổng (0–100) suy ra từ các kiểm tra.
pub fn score(checks: &[Check]) -> u32 {
    if checks.is_empty() {
        return 0;
    }
    let total: i32 = checks
        .iter()
        .map(|c| match c.level {
            Level::Ok => 100,
            Level::Info => 100,
            Level::Warn => 65,
            Level::Bad => 25,
        })
        .sum();
    (total / checks.len() as i32).clamp(0, 100) as u32
}
