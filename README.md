# AcerCare

Thay thế Acer Care Center bằng một ứng dụng Windows **một file duy nhất**, không service nền,
không telemetry, không phụ thuộc .NET / WebView2 / VC++ Redistributable.

## Tải xuống

**[⬇ Tải AcerCareSetup.exe (8,2 MB)](https://github.com/tranhle123452020-collab/acercare/releases/latest/download/AcerCareSetup.exe)**

Hoặc [bản ZIP kèm hướng dẫn tiếng Việt (4,28 MB)](https://github.com/tranhle123452020-collab/acercare/releases/latest/download/AcerCare-v1.0.zip) · [Tất cả bản phát hành](https://github.com/tranhle123452020-collab/acercare/releases)

Double-click file tải về → bấm **Yes** khi Windows hỏi quyền → **Cài đặt** → **Mở AcerCare**.
Chạy được trên Windows 10/11 x64, không cần cài thêm thành phần nào.

Giao diện dựng theo bố cục Acer Care Center gốc (sidebar 6 mục, header 4 icon, tab gạch chân)
với phong cách liquid glass: kính mờ, viền sáng, đổ bóng mềm, nền gradient.

```text
┌────────────────────────────────────────────────────────┐
│ ‹  Acer Care Center              ♪  ⚙  i  ×            │
├──────────────┬─────────────────────────────────────────┤
│ My System    │ Summary │ Hardware configuration        │
│ Checkup      │ ─────────────────────────────────────    │
│ Tuneup       │ Processor : 12th Gen Intel Core ...     │
│ Update       │ Memory    : 16 GB                       │
│ Support      │ Hard drive: Samsung SSD 477 GB          │
│ Recovery Mgmt│ ...                                     │
└──────────────┴─────────────────────────────────────────┘
```

## Tính năng

| Trang | Nội dung |
|---|---|
| **My System** | CPU, RAM từng khe, GPU, ổ đĩa + dung lượng trống, BIOS, OS, workgroup, card mạng |
| **Checkup** | 7 kiểm tra + điểm sức khoẻ 0–100; nút bật/tắt giới hạn sạc 80% ngay trong thẻ Pin |
| **Tuneup** | Startup Applications (bật/tắt thật qua `StartupApproved`), dọn tệp tạm, thùng rác, mở cleanmgr/dfrgui |
| **Update** | Tồn kho driver, thiết bị báo lỗi, bàn giao sang Windows Update |
| **Support** | Thông tin model/serial + liên kết hỗ trợ Acer |
| **Recovery Management** | Liên kết tới khôi phục của Windows |

Ngoài ra: tự áp lại giới hạn sạc sau khi đăng nhập (task SYSTEM), cài/gỡ từ trong app.

Đọc chi tiết phạm vi thay thế, những gì **không** làm được và lý do kỹ thuật:
[`docs/ANALYSIS.md`](docs/ANALYSIS.md) — mục 13, 17, 18, 19.

## Yêu cầu

- Windows 10/11 **x64**
- Quyền **Administrator** — `root\wmi:BatteryControl` từ chối truy cập nếu không elevated
- Tính năng pin chỉ hoạt động trên Acer có firmware hỗ trợ; các trang khác chạy trên mọi Windows

## Build

Cần Rust (MSVC) + Windows SDK (để có `rc.exe` nhúng manifest).

```powershell
cd rust
powershell -ExecutionPolicy Bypass -File .\build.ps1
```

`build.ps1` làm đúng 3 việc:

1. Build `AcerCare.exe` (`cargo build --release -p acerbat-gui`)
2. Copy vào `crates/acercare-setup/payload/` để nhúng
3. Build `AcerCareSetup.exe`

Kết quả: `rust/target/release/AcerCareSetup.exe` — copy file này cho người khác là dùng được.

Cài im lặng: `AcerCareSetup.exe /S`

> **Đừng** build riêng `acercare-setup` khi chưa chạy `build.ps1`: payload chưa có sẽ tạo ra
> bộ cài rỗng. `build.rs` có cờ `HAS_PAYLOAD` để vẫn biên dịch được, nhưng cài sẽ báo lỗi.

## Cấu trúc

```
acer-fix/
├── README.md                     ← file này
├── LICENSE                       MIT (font dùng OFL, xem rust/assets/OFL.txt)
├── .gitignore
├── docs/
│   └── ANALYSIS.md               phân tích gốc + chi tiết kỹ thuật
├── rust/
│   ├── Cargo.toml / Cargo.lock
│   ├── .cargo/config.toml        CRT tĩnh -> không cần VC++ Redist
│   ├── build.ps1                 đóng gói 1 file
│   ├── assets/                   Noto Sans Regular/Bold + OFL.txt
│   └── crates/
│       ├── acerbat-core/         WMI, registry, chẩn đoán, dọn dẹp, deploy
│       ├── acerbat-gui/          AcerCare.exe (egui)
│       └── acercare-setup/       AcerCareSetup.exe (nhúng payload)
```

## Tự chứa

| Yếu tố | Cách |
|---|---|
| Không cần VC++ Redist | `-C target-feature=+crt-static` |
| Không cần .NET / WebView2 / Node | egui + glow (OpenGL của Windows) |
| Không cần cài font | Noto Sans nhúng trong exe (đầy đủ dấu tiếng Việt) |
| Không cần service/COM registration | một process, tự xin quyền qua manifest |
| Không cần mạng | mọi dữ liệu từ WMI/Win32 cục bộ |

`rust/target/` và `rust/crates/acercare-setup/payload/` được gitignore — sinh lại bằng `build.ps1`.

## Gỡ cài đặt

*Settings → Apps → AcerCare → Uninstall*, hoặc:

```powershell
& "C:\Program Files\AcerCare\AcerCare.exe" --uninstall
```
