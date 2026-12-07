//! Đọc trạng thái nguồn/pin từ Win32 API (không cần quyền admin).

use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

#[derive(Debug, Clone, Copy)]
pub struct SysPower {
    pub percent: u8,
    pub ac_online: bool,
    pub charging: bool,
}

/// `BatteryLifePercent` = 255 nghĩa là "không xác định".
pub fn power() -> Option<SysPower> {
    unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut status).is_err() {
            return None;
        }
        if status.BatteryLifePercent == 255 {
            return None;
        }
        Some(SysPower {
            percent: status.BatteryLifePercent,
            ac_online: status.ACLineStatus == 1,
            // BatteryFlag bit 3 (0x08) = đang sạc
            charging: status.BatteryFlag & 0x08 != 0,
        })
    }
}
