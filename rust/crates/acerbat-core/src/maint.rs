//! Bảo trì hệ thống: quét và dọn thư mục tạm, thùng rác.
//!
//! Nguyên tắc an toàn: CHỈ đụng vào các thư mục tạm đã biết. Không bao giờ
//! chạm Desktop / Documents / Downloads / thư mục người dùng.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct CleanTarget {
    pub name: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub files: u64,
}

impl CleanTarget {
    pub fn mb(&self) -> f64 {
        self.bytes as f64 / 1024.0 / 1024.0
    }
}

/// Duyệt đệ quy, cộng dồn kích thước. Bỏ qua lỗi quyền.
fn dir_size(path: &Path) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut files = 0u64;

    let Ok(rd) = std::fs::read_dir(path) else {
        return (0, 0);
    };

    for entry in rd.flatten() {
        let p = entry.path();
        match entry.file_type() {
            Ok(ft) if ft.is_dir() => {
                let (b, f) = dir_size(&p);
                bytes += b;
                files += f;
            }
            Ok(ft) if ft.is_file() => {
                if let Ok(md) = entry.metadata() {
                    bytes += md.len();
                    files += 1;
                }
            }
            _ => {}
        }
    }
    (bytes, files)
}

fn temp_dirs() -> Vec<(String, PathBuf)> {
    let mut v = Vec::new();

    if let Ok(t) = std::env::var("TEMP") {
        v.push(("Tệp tạm của bạn".to_string(), PathBuf::from(t)));
    }
    let win_temp = PathBuf::from(r"C:\Windows\Temp");
    if win_temp.exists() {
        v.push(("Tệp tạm của Windows".to_string(), win_temp));
    }
    let crash = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default())
        .join(r"CrashDumps");
    if crash.exists() {
        v.push(("Báo cáo lỗi (CrashDumps)".to_string(), crash));
    }

    v
}

/// Quét dung lượng các mục có thể dọn. Chỉ đọc.
pub fn scan() -> Vec<CleanTarget> {
    temp_dirs()
        .into_iter()
        .map(|(name, path)| {
            let (bytes, files) = dir_size(&path);
            CleanTarget {
                name,
                path,
                bytes,
                files,
            }
        })
        .collect()
}

/// Xoá nội dung bên trong một thư mục tạm (giữ lại chính thư mục đó).
/// Trả về (byte đã giải phóng, số mục không xoá được).
pub fn clean(target: &CleanTarget) -> (u64, u64) {
    let mut freed = 0u64;
    let mut failed = 0u64;

    let Ok(rd) = std::fs::read_dir(&target.path) else {
        return (0, 1);
    };

    for entry in rd.flatten() {
        let p = entry.path();
        let size = if p.is_dir() { dir_size(&p).0 } else { entry.metadata().map(|m| m.len()).unwrap_or(0) };

        let ok = if p.is_dir() {
            std::fs::remove_dir_all(&p).is_ok()
        } else {
            std::fs::remove_file(&p).is_ok()
        };

        if ok {
            freed += size;
        } else {
            failed += 1;
        }
    }

    (freed, failed)
}

/// Dọn thùng rác bằng API Shell.
pub fn empty_recycle_bin() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{
        SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND,
    };

    unsafe {
        SHEmptyRecycleBinW(
            None,
            PCWSTR::null(),
            SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
        )
        .is_ok()
    }
}
