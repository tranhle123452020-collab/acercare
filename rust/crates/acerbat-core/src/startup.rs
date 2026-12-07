//! Danh sách ứng dụng khởi động cùng Windows (Run keys + StartupApproved).
//!
//! Cơ chế giống Task Manager: trạng thái bật/tắt nằm ở khoá
//! `...\Explorer\StartupApproved\Run`, giá trị nhị phân 4+ byte.
//! Byte đầu chẵn = đang bật, lẻ = đã tắt.

use anyhow::{Context, Result};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::WIN32_ERROR;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegEnumValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_BINARY,
    REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_WOW: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APPROVED_WOW: &str =
    r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

#[derive(Debug, Clone)]
pub struct StartupItem {
    pub name: String,
    pub command: String,
    pub enabled: bool,
    pub scope: &'static str,
    pub hkcu: bool,
    pub wow: bool,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn open(root: HKEY, path: &str, access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Option<HKEY> {
    let mut hk = HKEY::default();
    let p = wide(path);
    if RegOpenKeyExW(root, PCWSTR(p.as_ptr()), 0, access, &mut hk).is_ok() {
        Some(hk)
    } else {
        None
    }
}

/// Liệt kê giá trị chuỗi của một khoá.
unsafe fn enum_strings(root: HKEY, path: &str) -> Vec<(String, String)> {
    let Some(hk) = open(root, path, KEY_READ) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let mut index = 0u32;

    loop {
        let mut name = [0u16; 512];
        let mut name_len = name.len() as u32;
        let mut data = [0u8; 8192];
        let mut data_len = data.len() as u32;
        let mut ty = 0u32;

        let rc = RegEnumValueW(
            hk,
            index,
            PWSTR(name.as_mut_ptr()),
            &mut name_len,
            None,
            Some(&mut ty),
            Some(data.as_mut_ptr()),
            Some(&mut data_len),
        );

        if rc != WIN32_ERROR(0) {
            break;
        }
        index += 1;

        if ty != REG_SZ.0 && ty != REG_EXPAND_SZ.0 {
            continue;
        }

        let n = String::from_utf16_lossy(&name[..name_len as usize]);
        let bytes = &data[..data_len as usize];
        let mut units = Vec::with_capacity(bytes.len() / 2);
        for ch in bytes.chunks_exact(2) {
            units.push(u16::from_le_bytes([ch[0], ch[1]]));
        }
        let value = String::from_utf16_lossy(&units)
            .trim_end_matches('\0')
            .to_string();
        out.push((n, value));
    }

    let _ = RegCloseKey(hk);
    out
}

unsafe fn read_bytes(root: HKEY, path: &str, name: &str) -> Option<Vec<u8>> {
    let sub = wide(path);
    let val = wide(name);
    let mut buf = [0u8; 64];
    let mut size = buf.len() as u32;
    let mut ty = windows::Win32::System::Registry::REG_VALUE_TYPE::default();

    let rc = windows::Win32::System::Registry::RegGetValueW(
        root,
        PCWSTR(sub.as_ptr()),
        PCWSTR(val.as_ptr()),
        windows::Win32::System::Registry::RRF_RT_REG_BINARY,
        Some(&mut ty),
        Some(buf.as_mut_ptr() as *mut _),
        Some(&mut size),
    );

    if rc.is_ok() && size > 0 {
        Some(buf[..size as usize].to_vec())
    } else {
        None
    }
}

/// Đọc toàn bộ ứng dụng khởi động.
pub fn list() -> Vec<StartupItem> {
    let mut out = Vec::new();

    for (hkcu, root, run, approved, scope, wow) in [
        (true, HKEY_CURRENT_USER, RUN, APPROVED, "Người dùng", false),
        (false, HKEY_LOCAL_MACHINE, RUN, APPROVED, "Máy", false),
        (false, HKEY_LOCAL_MACHINE, RUN_WOW, APPROVED_WOW, "Máy (32-bit)", true),
    ] {
        for (name, command) in unsafe { enum_strings(root, run) } {
            let enabled = unsafe { read_bytes(root, approved, &name) }
                .map(|b| b.first().map(|v| v % 2 == 0).unwrap_or(true))
                .unwrap_or(true);
            out.push(StartupItem {
                name,
                command,
                enabled,
                scope,
                hkcu,
                wow,
            });
        }
    }

    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Bật/tắt một mục (ghi StartupApproved).
pub fn set_enabled(item: &StartupItem, on: bool) -> Result<()> {
    let root = if item.hkcu {
        HKEY_CURRENT_USER
    } else {
        HKEY_LOCAL_MACHINE
    };
    let path = if item.wow { APPROVED_WOW } else { APPROVED };

    unsafe {
        let mut hk = HKEY::default();
        let p = wide(path);
        RegCreateKeyExW(
            root,
            PCWSTR(p.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hk,
            None,
        )
        .ok()
        .context("không mở được khoá StartupApproved")?;

        let mut data = [0u8; 12];
        data[0] = if on { 0x02 } else { 0x03 };
        let name = wide(&item.name);
        let rc = RegSetValueExW(
            hk,
            PCWSTR(name.as_ptr()),
            0,
            REG_BINARY,
            Some(&data),
        );
        let _ = RegCloseKey(hk);
        rc.ok().context("không ghi được trạng thái khởi động")?;
    }

    Ok(())
}
