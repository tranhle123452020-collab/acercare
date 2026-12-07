//! `acerbat-core` — lõi thay thế Acer Care Center cho phần pin.
//!
//! Chỉ phụ thuộc `windows` + `serde`; không UI, không telemetry, không mạng.

pub mod deploy;
pub mod diag;
pub mod elevation;
pub mod maint;
pub mod model;
pub mod policy;
pub mod startup;
pub mod sys;
pub mod sysinfo;
pub mod wmi;

pub use elevation::is_elevated;
pub use model::{Capabilities, FeatureState, Snapshot};
pub use policy::{load, reconcile, save, DesiredState, ReconcileReport};
pub use wmi::{namespace_readable, Backend, HwProfile, Prop};

/// Phiên bản giao thức IPC — tăng khi thay đổi format message.
pub const IPC_PROTOCOL_VERSION: u32 = 1;

/// Đặt console sang UTF-8 để tiếng Việt không bị mojibake.
/// Gọi ở đầu `main()` của mọi binary.
pub fn enable_utf8_console() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Console::{SetConsoleCP, SetConsoleOutputCP};
        let _ = SetConsoleOutputCP(65001);
        let _ = SetConsoleCP(65001);
    }
}
