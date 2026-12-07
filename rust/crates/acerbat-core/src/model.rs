//! Mô hình dữ liệu thuần (không phụ thuộc Windows) — dễ unit-test.

use serde::{Deserialize, Serialize};

/// Bit 0 của `uFunctionList`: firmware có hỗ trợ chế độ "giới hạn sạc 80%".
pub const FUNC_HEALTH_MODE: u8 = 0x01;
/// Bit 1: firmware có hỗ trợ chế độ hiệu chuẩn pin.
pub const FUNC_CALIBRATION: u8 = 0x02;

/// Chỉ số pin mà firmware Acer luôn dùng (xem driver Linux `acer-wmi-battery`).
pub const ACER_BATTERY_INDEX: u8 = 0x01;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FeatureState {
    /// Firmware không khai báo tính năng này -> UI phải ẩn, không phải lỗi.
    Unsupported,
    Off,
    On,
}

impl FeatureState {
    pub fn from_flag(present: bool, value: u8) -> Self {
        if !present {
            FeatureState::Unsupported
        } else if value > 0 {
            FeatureState::On
        } else {
            FeatureState::Off
        }
    }

    pub fn is_on(self) -> bool {
        matches!(self, FeatureState::On)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            FeatureState::Unsupported => "unsupported",
            FeatureState::Off => "off",
            FeatureState::On => "on",
        }
    }
}

/// Kết quả đọc từ firmware: khả năng + trạng thái hiện tại.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Capabilities {
    pub health_mode: FeatureState,
    pub calibration: FeatureState,
    pub function_list: u8,
}

impl Capabilities {
    /// Giải mã output 8 byte của WMI method "GetBatteryHealthControlStatus":
    /// [uFunctionList, uReturn0, uReturn1, uFunctionStatus0..4]
    pub fn from_status_buffer(buf: &[u8]) -> Option<Self> {
        if buf.len() < 8 {
            return None;
        }
        let list = buf[0];
        Some(Capabilities {
            health_mode: FeatureState::from_flag(list & FUNC_HEALTH_MODE != 0, buf[3]),
            calibration: FeatureState::from_flag(list & FUNC_CALIBRATION != 0, buf[4]),
            function_list: list,
        })
    }
}

/// Ảnh chụp toàn bộ trạng thái pin — dùng cho GUI.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Snapshot {
    pub caps: Capabilities,
    pub percent: u8,
    pub ac_online: bool,
    pub charging: bool,
    /// Công suất nạp (mW), None nếu firmware không báo.
    pub rate_mw: Option<u32>,
    /// Nhiệt độ pin (°C), None nếu không đọc được.
    pub temp_c: Option<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_health_mode_on() {
        // list = 0b11, status[0]=1 (health on), status[1]=0
        let buf = [0x03, 0, 0, 1, 0, 0, 0, 0];
        let c = Capabilities::from_status_buffer(&buf).unwrap();
        assert_eq!(c.health_mode, FeatureState::On);
        assert_eq!(c.calibration, FeatureState::Off);
    }

    #[test]
    fn unsupported_when_bit_clear() {
        let buf = [0x00, 0, 0, 1, 1, 0, 0, 0];
        let c = Capabilities::from_status_buffer(&buf).unwrap();
        assert_eq!(c.health_mode, FeatureState::Unsupported);
        assert_eq!(c.calibration, FeatureState::Unsupported);
    }

    #[test]
    fn short_buffer_is_rejected() {
        assert!(Capabilities::from_status_buffer(&[0x03, 0]).is_none());
    }
}
