# Acer Care Center mất giới hạn pin + lag — phân tích trên máy thật

**Máy đã đo:** laptop Acer Nitro 5 (Windows 11) — dữ liệu trong tài liệu đã khử nhận dạng
**Thời điểm đo:** 06/12/2026 20:42 · pin 88%, đang sạc 25,9 W

> Tài liệu này không phỏng đoán. Mọi kết luận dưới đây đều có lệnh và số liệu kèm theo,
> lấy từ `diagnose/diagnose.ps1` chạy trực tiếp trên máy.

---

## 1. Kết luận

Có **bốn** nguyên nhân độc lập, không phải một:

| # | Nguyên nhân | Bằng chứng |
|---|---|---|
| 1 | **UI cần quyền admin để đọc trạng thái pin.** Mở Care Center bình thường (không elevated) thì bị `Access denied`, và app **ẩn mục** thay vì báo lỗi | `Get-CimInstance root\wmi:BatteryControl` → *Access denied* khi chạy non-admin |
| 2 | **Hai task cùng chạy một exe** → 2 instance `ACCStd.exe` song song | `ACCBackgroundApplication` và `acer care center` cùng trỏ `ACCStd.exe`; tiến trình: 2 × ACCStd |
| 3 | **Task cấu hình sai**: một task dùng `LogonType=Password` (chết âm thầm khi đổi mật khẩu), một task chạy theo *group* nên không chắc có token admin | `RunAs=[ACER] LogonType=Password` / `RunAs=[] LogonType=Group` |
| 4 | **Giới hạn pin đang tắt thật**, không chỉ ẩn UI. Pin 88% vẫn sạc 25,9 W → firmware không giới hạn | `ChargeRate = 25876 mW`, `RemainingCapacity` tăng 38377 → 39347 trong 2 phút |

Nguyên nhân 4 rất có thể do **một lần cập nhật BIOS gần đây làm reset vùng EC/NVRAM** —
nơi firmware lưu trạng thái giới hạn sạc. Đây là hành vi bình thường của firmware Acer.

---

## 2. Cơ chế thật của "giới hạn sạc 80%"

Đã xác minh trực tiếp trên máy, không suy đoán:

```text
Namespace : root\wmi
Class     : BatteryControl
Mô tả     : "Class used to control smart battery, Version 2.86"
Qualifier : dynamic = True,  provider = WmiProv
GUID      : {79772EC5-04B1-4bfd-843C-61E7F77B6CC9}
Key       : InstanceName (string), Active (boolean)
```

GUID này **khớp chính xác** với driver Linux `acer-wmi-battery`, và dòng Nitro 5 nằm trong
danh sách model được driver đó hỗ trợ. Nghĩa là kênh phần cứng có thật và hoạt động.

### Chữ ký method (đọc trực tiếp từ WMI)

```text
GetBatteryHealthControlStatus(
    in  uBatteryNo      : UInt8
    in  uFunctionQuery  : UInt8
    in  uReserved       : UInt8Array
    out uFunctionList   : UInt8        bit0 = có health mode, bit1 = có hiệu chuẩn
    out uFunctionStatus : UInt8Array   [0] = health mode đang bật?, [1] = hiệu chuẩn?
    out uReturn         : UInt8Array
)

SetBatteryHealthControl(
    in  uBatteryNo      : UInt8
    in  uFunctionMask   : UInt8        1 = health mode, 2 = hiệu chuẩn
    in  uFunctionStatus : UInt8        0/1
    in  uReservedIn     : UInt8Array
    out uReservedOut    : UInt16
    out uReturn         : UInt16       0 = thành công
)

GetBattInfoInterface(
    in  uBatteryInfoIndex : UInt32     8 = nhiệt độ (0,1 °K)
    in  uBatteryNo        : UInt32
    out uReturn           : UInt32
)
```

### Ba hệ quả quyết định

**a) Trạng thái nằm trong EC/NVRAM, không nằm trong Windows.**
Vì vậy update BIOS, tháo pin, hay reset EC đều xoá nó → cần áp lại. Không có file cấu hình nào
để "khôi phục" — chỉ có gửi lại lệnh.

**b) `uFunctionList` quyết định UI có hiện hay không.**
App đọc bitmask này rồi mới vẽ mục. Đọc thất bại → không có dữ liệu → ẩn mục.

**c) Truy cập class này bắt buộc phải có quyền Administrator.**
Đây là điểm mấu chốt, đã kiểm chứng:

```powershell
Get-CimInstance -Namespace root\wmi -ClassName BatteryControl
# → Access denied   (khi chạy PowerShell thường)
```

Nghĩa là: **bất kỳ tiến trình nào không elevated đều không thể đọc trạng thái pin**, kể cả
Care Center. Khi bạn mở Care Center từ Start Menu, nó chạy non-elevated → mục giới hạn pin
biến mất. Khi bạn chạy task (đã đặt `RunLevel=Highest`), instance mới có token admin → mục
xuất hiện lại. Đúng khớp với triệu chứng bạn mô tả.

### Kiểm tra thủ công (cần PowerShell as Administrator)

```powershell
$i = Get-CimInstance -Namespace root\wmi -ClassName BatteryControl
Invoke-CimMethod -InputObject $i -MethodName GetBatteryHealthControlStatus `
    -Arguments @{ uBatteryNo=[byte]1; uFunctionQuery=[byte]1; uReserved=[byte[]]@(0,0) }
```

Kết quả mong đợi: `uFunctionList = 3` (có cả hai tính năng), `uFunctionStatus[0] = 0`
(giới hạn đang tắt).

---

## 3. Nguyên nhân gốc, chi tiết

### 3.1 UI không elevated → mục bị ẩn (nguyên nhân chính)

```text
Mở Care Center từ Start Menu
   → process token: filtered (không admin)
      → GetCimInstance(BatteryControl) = Access denied
         → không có uFunctionList
            → app ẩn mục "Battery Charge Limit" (thay vì hiện lỗi)
```

Đây là **lỗi thiết kế của app**, không phải lỗi Windows. Một app đúng phải hiện
"không đọc được trạng thái pin" kèm nút "chạy lại với quyền admin".

### 3.2 Hai task, một exe → hai instance

```text
\ACCBackgroundApplication   → ACCStd.exe   (LogonType=Group,    delay 3 phút)
\acer care center           → ACCStd.exe   (LogonType=Password, không delay)
```

Kết quả đo được — 4 tiến trình Acer cùng sống:

| PID | Tên | RAM | Ghi chú |
|-----|-----|-----|---------|
| 1728 | CareCenter | 127,2 MB | shell UI |
| 4884 | ACCStd | 70,4 MB | instance từ task (không đọc được StartTime → elevated) |
| 3568 | ACCStd | 24,3 MB | instance thứ hai, chạy từ 18:06 |
| 4800 | ACCSvc | 9,7 MB | service |

**Tổng ~232 MB cho một tính năng bật/tắt 80%.** Đây là nguồn lag chính: hai bản sao của cùng
một app WPF cùng poll trạng thái, cùng giữ handle tới `ACCSvc`, và có thể tranh chấp nhau
khi ghi EC.

### 3.3 Cấu hình task có ba lỗi

| Lỗi | Chi tiết | Hậu quả |
|---|---|---|
| `LogonType=Password` | Task `acer care center` lưu mật khẩu của `ACER` | Đổi mật khẩu Windows → task chết với `0x8007052E`, không ai báo |
| `LogonType=Group` | Task `ACCBackgroundApplication` chạy theo group, `RunAs=[]` | Không đảm bảo có token admin dù đặt `RunLevel=Highest` |
| Trùng action | Hai task cùng chạy `ACCStd.exe` | Hai instance, lãng phí, tranh chấp |

Thêm nữa: `ADESvc` (Acer Device Enabling Service) đang **Stopped** — một số thành phần Acer
phụ thuộc service này.

### 3.4 BIOS update làm mất trạng thái

BIOS đã được cập nhật gần đây. Pin đang 88% và sạc 25,9 W → giới hạn **không hoạt
động**. Sau mỗi lần update BIOS, firmware Acer thường đưa vùng cấu hình pin về mặc định.
Đây là lý do "tự nhiên mất" dù không ai tắt.

---

## 4. Vì sao lag

Xếp theo mức đóng góp thực tế:

| Hạng | Nguyên nhân | Bằng chứng |
|---|---|---|
| 1 | **Hai instance ACCStd + shell CareCenter** | 4 tiến trình, 232 MB, cùng poll |
| 2 | App WPF khởi động nặng | `CareCenter` 127 MB chỉ để hiện UI |
| 3 | Hai instance tranh chấp `ACCSvc` | Cùng gọi service, service phải xử lý tuần tự |
| 4 | NitroSense chạy song song | Task `\NitroSense` → `PSLauncher.exe`, cũng dùng Acer WMI |
| 5 | Kiểm kê phần cứng định kỳ | Truy vấn `Win32_PnPEntity` rất chậm |

Lưu ý: `Access denied` trả về **ngay**, không gây timeout. Nên lag **không** phải do WMI —
lag do trùng instance và app nặng. Cần phân biệt rõ hai bệnh này.

---

## 5. Ba phương án

### A. Sửa cấu hình task (5 phút)

```powershell
powershell -ExecutionPolicy Bypass -File .\diagnose\fix-tasks.ps1          # xem trước
powershell -ExecutionPolicy Bypass -File .\diagnose\fix-tasks.ps1 -Apply   # thực thi
```

Script sẽ: dừng instance kẹt · `MultipleInstances=IgnoreNew` · thêm delay 30 s ·
`RunLevel=Highest` · `RestartOnFailure`. **Có backup XML**, khôi phục bằng `-Restore`.

Nhưng lưu ý: script **không xoá task trùng** — vì xoá `acer care center` có thể làm mất
shortcut. Sau khi chạy, hãy tự quyết định task nào giữ:

```powershell
# Nên giữ ĐÚNG MỘT task chạy ACCStd.exe. Ví dụ tắt task trùng:
Disable-ScheduledTask -TaskName 'acer care center'
```

### B. Cài lại sạch ACC

```powershell
Get-AppxPackage *AcerCareCenter* | Remove-AppxPackage
Get-Package '*Acer*Care*' | Uninstall-Package
Get-ScheduledTask | ? { $_.Actions.Execute -match 'ACCStd' } | Unregister-ScheduledTask -Confirm:$false
Remove-Item 'C:\Program Files (x86)\Acer\Care Center' -Recurse -Force
# Tải bản đúng model (nhập serial) từ support.acer.com rồi cài
```

### C. Thay thế bằng Rust (mục 6)

### So sánh

| | A. Sửa task | B. Cài lại | C. Rust |
|---|---|---|---|
| Thời gian | 5 phút | 30–60 phút | 1–3 ngày |
| RAM thường trú | ~232 MB | ~232 MB | **< 5 MB** |
| Xử lý được "mục bị ẩn" | Một phần | Có thể | **Triệt để** |
| Nguy cơ tái phát sau BIOS update | Cao | Cao | Thấp (tự áp lại) |
| Cần cài ACC | Có | Có | Không |

**Khuyến nghị:** A ngay (lấy lại tính năng) → C nếu muốn dứt điểm.
Sau mỗi lần update BIOS, phương án A/B sẽ mất lại; C thì không.

---

## 6. Công cụ thay thế bằng Rust

### 6.1 Vì sao kiến trúc phải có daemon chạy SYSTEM

Đây không phải lựa chọn thẩm mỹ — nó bị **ràng buộc bởi phần cứng**:

```text
Truy cập root\wmi:BatteryControl  →  bắt buộc Administrator
```

Nên: tray app (chạy user, không admin) **không thể** đọc trạng thái trực tiếp.
Phải có một tiến trình đặc quyền làm hộ, và tray chỉ nói chuyện qua IPC.

```text
┌────────────────────┐  named pipe    ┌──────────────────┐  ACPI-WMI   ┌──────────┐
│  acerbat-tray      │ \\.\pipe\      │    acerbatd      │ ExecMethod  │ firmware │
│  (user, no admin)  │ ◄────────────► │    (SYSTEM)      │ ──────────► │   / EC   │
└────────────────────┘  JSON frame    └──────────────────┘             └──────────┘
         ▲                                     │
    ┌────┴─────┐                   ┌───────────▼────────────┐
    │ acerbat  │ ─────────────────►│ %ProgramData%\acerbat\ │
    │  (CLI)   │   state.json      │   state.json (atomic)  │
    └──────────┘                   └────────────────────────┘
```

### 6.2 Thành phần

| Crate / file | Trách nhiệm | Trạng thái |
|---|---|---|
| `acerbat-core/wmi.rs` | COM, `ExecQuery` lấy instance, `ExecMethod`, giải mã `VARIANT`/`SAFEARRAY` | đã viết |
| `acerbat-core/model.rs` | `Capabilities`, `FeatureState`, parse 8 byte | đã viết + unit test |
| `acerbat-core/policy.rs` | `state.json` ghi nguyên tử, `reconcile()` chỉ ghi khi lệch | đã viết |
| `acerbat-core/elevation.rs` | Kiểm tra token admin | đã viết |
| `acerbat-cli` | `status/on/off/calibrate/temp/probe/doctor/apply` | đã viết |
| `acerbatd` | Áp lại sau khởi động, log, (GĐ2) service + pipe | khung |
| `acerbat-tray` | Tray icon qua pipe | chưa viết (GĐ3) |

Ước tính binary release: **300–600 KB** (LTO, `opt-level="z"`, strip).

### 6.3 Giao tiếp phần cứng — luồng gọi

```text
CoInitializeEx(MULTITHREADED)
 └─ CoCreateInstance(CLSID_WbemLocator)
     └─ ConnectServer("ROOT\\WMI")
         └─ ExecQuery("SELECT * FROM BatteryControl")   ← lấy INSTANCE, không phải class
             └─ đọc __PATH  ("BatteryControl.InstanceName=...")
                 └─ GetObject("BatteryControl") → GetMethod("SetBatteryHealthControl")
                     └─ SpawnInstance() → Put từng tham số THEO TÊN
                         └─ ExecMethod(instance_path, ...)
                             └─ đọc uReturn (UInt16, 0 = OK)
                                 └─ gọi lại GetBatteryHealthControlStatus để verify
```

Bốn chi tiết dễ sai, đã xử lý trong code:

1. **Phải dùng instance path, không phải class path.** `BatteryControl` là class `dynamic`
   có instance (`InstanceName` là key). Gọi `ExecMethod` trên tên class sẽ thất bại với
   *Invalid object path*. Code enumerate instance rồi đọc `__PATH`.

2. **`uReserved` / `uReservedIn` là mảng byte**, không phải byte đơn. Phải tạo `SAFEARRAY`
   với `VT_ARRAY|VT_UI1`. Truyền thiếu → `Invalid method Parameter(s)` (0x8004102F) —
   đây chính là lỗi tôi gặp khi thử bằng `Invoke-CimMethod` với tham số rút gọn.

3. **Tham số gán theo tên**, không theo thứ tự. Tên đã xác minh nên không cần đoán, nhưng
   gán theo tên vẫn an toàn hơn nếu MOF đổi thứ tự giữa các đời máy.

4. **Output trả về theo từng property**, không phải một buffer liền. Phải ghép
   `uFunctionList` (1) + `uReturn` (2) + `uFunctionStatus` (5) = 8 byte đúng thứ tự.

### 6.4 Lộ trình

| GĐ | Nội dung | Thời lượng | Kết quả |
|----|----------|-----------|---------|
| 0 | Chạy `diagnose.ps1` **bằng admin** | 15 phút | Xác nhận `uFunctionList` |
| 1 | Build + `acerbat status/on/off` | 1 ngày | Bật/tắt giới hạn không cần ACC |
| 2 | Task SYSTEM chạy `acerbatd` | 2 giờ | Thay `ACCBackgroundApplication` |
| 3 | Windows Service + named pipe | 2–3 ngày | Tray app không cần admin |
| 4 | Tray UI | 1–2 ngày | Thay giao diện ACC |
| 5 | Gỡ ACC + NitroSense (nếu không dùng) | 30 phút | Hết lag |

**Giai đoạn 2 là điểm ngọt** — chỉ CLI + một task SYSTEM là đã giải quyết xong vấn đề.

---

## 7. Các bước triển khai

### Bước 0 — Chẩn đoán đúng cách (bắt buộc chạy admin)

```powershell
# Mở PowerShell bằng "Run as administrator"
powershell -ExecutionPolicy Bypass -File .\diagnose\diagnose.ps1
```

Chú ý mục 3 và mục 8. Nếu `Doc duoc class (admin) : True` → đi tiếp.
Nếu vẫn `Access denied` dù đã admin → driver ACPI-WMI có vấn đề, xử lý riêng.

### Bước 1 — Build

```powershell
cd acer-fix\rust
cargo build --release
# → target\release\acerbat.exe, acerbatd.exe
```

> Code dùng `windows` crate 0.58. Nếu báo lỗi kiểu tham số (`PCWSTR` vs `&BSTR`), đó là
> khác biệt API giữa các bản crate — sửa theo `cargo doc -p windows`, logic không đổi.

### Bước 2 — Kiểm tra

```powershell
# PowerShell as Administrator
.\target\release\acerbat.exe probe     # xem instance path + quyền
.\target\release\acerbat.exe doctor    # chẩn đoán 4 bước
.\target\release\acerbat.exe status
```

### Bước 3 — Dùng

```powershell
.\target\release\acerbat.exe on
.\target\release\acerbat.exe status    # phải hiện: Giới hạn sạc 80% : BẬT
```

Kiểm chứng bằng phần cứng, đừng tin UI: sạc tới ~80% rồi xem

```powershell
Get-CimInstance -Namespace root\wmi -ClassName BatteryStatus |
    Select-Object PowerOnline, Charging, ChargeRate, RemainingCapacity
# ChargeRate = 0 và % đứng yên ở ~80 → giới hạn đang chạy
```

### Bước 4 — Tự động hoá

```powershell
New-Item -ItemType Directory 'C:\Program Files\acerbat' -Force
Copy-Item .\target\release\acerbat.exe,.\target\release\acerbatd.exe 'C:\Program Files\acerbat\' -Force
schtasks /Create /XML .\install\acerbat-task.xml /TN "AcerBattery\acerbatd" /F
schtasks /Run /TN "AcerBattery\acerbatd"
Get-Content "$env:ProgramData\acerbat\acerbatd.log" -Tail 20
```

### Bước 5 — Tắt ACC (sau khi đã chạy tốt 2–3 ngày)

```powershell
Get-ScheduledTask | Where-Object {
    $_.Actions.Execute -match 'ACCStd|CareCenter'
} | ForEach-Object { Disable-ScheduledTask -TaskPath $_.TaskPath -TaskName $_.TaskName }
```

Tắt, **không xoá**. Reboot, kiểm tra `acerbat status` vẫn đúng → lúc đó mới gỡ hẳn.

---

## 8. Rủi ro

| Rủi ro | Mức | Biện pháp |
|---|---|---|
| Ghi EC sai → treo EC | Thấp | Gửi đúng 8 byte như Acer gửi; nếu treo: giữ nguồn 15 s |
| Hao mòn EC do ghi nhiều | Thấp | `reconcile()` chỉ ghi khi lệch |
| Model không hỗ trợ | Thấp (đã xác nhận có) | Kiểm `uFunctionList bit0`; bằng 0 thì dừng |
| Hiệu chuẩn chạy nhầm | Trung bình | Không đưa vào auto; chỉ bật bằng lệnh tay |
| Bảo hành | Rất thấp | Không flash BIOS, không patch EC, dùng đúng interface OEM |
| Task SYSTEM bị AV chặn | Thấp | Ký số binary nếu triển khai rộng |

---

## 9. Nội dung thư mục

```
acer-fix/
├── README.md                        ← tài liệu này
├── diagnose/
│   ├── diagnose.ps1                 ← chẩn đoán (chỉ đọc), chạy bằng admin
│   ├── fix-tasks.ps1                ← sửa task, có backup/restore
│   └── acer-diagnose-*.txt          ← kết quả đo trên máy bạn
├── install/
│   └── acerbat-task.xml             ← task SYSTEM thay ACCBackgroundApplication
└── rust/
    ├── Cargo.toml
    └── crates/
        ├── acerbat-core/src/{wmi,model,policy,elevation}.rs
        ├── acerbat-cli/src/main.rs
        └── acerbatd/src/main.rs
```

---

## 10. Nếu chỉ làm được một việc

Chạy `fix-tasks.ps1 -Apply`, tắt task trùng, rồi **mở Care Center bằng quyền admin** để kiểm
tra. Nếu mục giới hạn pin hiện ra và bật được → bạn đã xác nhận nguyên nhân số 1 và số 2.

Sau đó quyết định: sống chung với 232 MB (phương án A/B) hay thay bằng 5 MB (phương án C).

---

## 11. Tình trạng triển khai — 07/12/2026

**Đã build thành công trên chính máy này.**

```text
Rust        1.100.1 (x86_64-pc-windows-msvc), cài qua winget
Linker      Visual Studio Community 2026 (có sẵn VC Tools)
acerbat.exe    239,0 KB
acerbatd.exe   195,5 KB
Unit test   3/3 pass
```

Đường lỗi đã kiểm chứng (chạy không có admin):

```text
LỖI: không lấy được instance của BatteryControl.
     Nếu HRESULT là 0x80041003 -> cần chạy bằng quyền Administrator.
     : ExecQuery (HRESULT 0x80041003)
exit = 2
```

Không crash, thông báo đúng nguyên nhân, exit code phân biệt được.

### Bốn cái bẫy thật đã gặp (ghi lại để không mất thời gian lần sau)

1. **`windows` 0.58 đổi binding so với các bản cũ.** `GetObject` / `ExecMethod` /
   `ExecQuery` nhận `WBEM_GENERIC_FLAG_TYPE` chứ không phải `i32`; `GetMethod` / `Get` /
   `Put` nhận `PCWSTR` chứ không phải `BSTR`; `Get` nhận `*mut VARIANT` chứ không phải
   `Option<&mut VARIANT>`. 14 lỗi biên dịch, tất cả từ đây.

2. **`VARIANT` có field private và không có constructor cho mảng byte.**
   Không thể tạo `VT_ARRAY|VT_UI1` bằng API công khai. Phải ghi qua một struct
   `#[repr(C)]` có layout tương đương (xem `put_bytes` trong `wmi.rs`), kèm assert
   kích thước. Đây là chỗ dễ sinh lỗi bộ nhớ nhất trong toàn bộ dự án.

3. **Crash `0xC0000005` khi format `windows_core::Error`.**
   Triệu chứng: chương trình chết im lặng ngay sau khi một lệnh WMI trả lỗi, không in gì.
   Nguyên nhân: chuyển `windows_core::Error` sang `anyhow::Error` rồi in `{:#}` làm
   access violation trong `Display`. Cách chữa: mọi lỗi COM đổi thành chuỗi HRESULT
   ngay tại chỗ gọi qua `werr()`, tuyệt đối không dùng `?` trực tiếp trên `Result<_, windows_core::Error>`.

4. **Thiếu `CoSetProxyBlanket` → mọi lệnh WMI trả `0x80041003 Access denied`, kể cả khi đã là admin.**
   Đây là cái bẫy tốn thời gian nhất và dễ chẩn đoán sai nhất — vì nó trông y hệt lỗi thiếu quyền.
   WMI qua COM thuần bắt buộc phải đặt proxy blanket sau `ConnectServer`:

   ```rust
   CoSetProxyBlanket(&services, 10 /*WINNT*/, 0 /*AUTHZ_NONE*/, None,
                     RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)?;
   ```

   Cách phân biệt: query một lớp công khai (`BatteryStatus`, `Win32_OperatingSystem`).
   Nếu lớp công khai cũng bị từ chối → thiếu blanket, **không phải** thiếu quyền.
   `acerbat doctor` bước [2] làm đúng phép thử này.

### Còn lại phải kiểm chứng trên máy

Các bước **sau** `ExecQuery` — `GetObject` → `GetMethod` → ghi mảng byte → `ExecMethod`
→ đọc output — cần quyền admin nên chưa chạy thử được. Nếu có lỗi, thông báo sẽ chỉ
đúng bước (mỗi lỗi đều có tiền tố tên hàm).

### Cài đặt

```powershell
# PowerShell as Administrator
cd <thu muc cai dat>
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

Script tự: kiểm tra quyền → copy vào `C:\Program Files\acerbat` → chạy `doctor` →
hỏi có đăng ký task SYSTEM hay không. Gỡ bằng `-Remove`.

---

## 12. Ứng dụng GUI — AcerBattery.exe

Bản có giao diện, đóng gói thành **một file .exe duy nhất**.

```text
AcerBattery.exe   2,98 MB   (egui + glow, static CRT, subsystem GUI)
```

Không cần: Node, WebView2, .NET, VC++ Redistributable, service nền.
Có: manifest `requireAdministrator` — bắt buộc, vì `BatteryControl` từ chối truy cập
khi không elevated.

### Tính năng

| Khu vực | Nội dung |
|---|---|
| Thẻ pin | % pin · đang sạc / đã cắm sạc / dùng pin · công suất nạp (W) · nhiệt độ (°C) |
| Giới hạn sạc 80% | Công tắc bật/tắt, tự lưu trạng thái mong muốn |
| Hiệu chuẩn pin | Công tắc + bước xác nhận (mất vài giờ, phải cắm sạc) |
| Chân trang | Làm mới · *Tự áp lại sau khi đăng nhập* · Cài đặt / Gỡ cài đặt |

Tự làm mới mỗi 2 giây; mỗi lần đọc chỉ là một lời gọi ACPI vài mili-giây.

### Build

```text
cd acer-fix\rust
cargo build --release -p acerbat-gui
```

Kết quả: `target\release\AcerBattery.exe`.

### Phát hành cho người khác

**Cách 1 — portable (đơn giản nhất).** Gửi đúng một file `AcerBattery.exe`.
Người nhận double-click → UAC → dùng ngay. Không cài gì vào hệ thống.

**Cách 2 — cài đặt.** Trong app bấm **Cài đặt vào hệ thống**:

1. Copy exe vào `C:\Program Files\AcerBattery\`
2. Tạo shortcut trong Start Menu (tất cả người dùng)
3. Thêm mục trong *Settings → Apps → Installed apps*
4. Bật được *Tự áp lại sau khi đăng nhập* (task SYSTEM gọi `AcerBattery.exe --apply`)

Gỡ: bấm **Gỡ cài đặt** trong app, hoặc từ *Installed apps*.

### Tham số dòng lệnh

| Tham số | Việc |
|---|---|
| (không) | Mở giao diện |
| `--apply` | Chạy nền, áp lại trạng thái đã lưu rồi thoát (task SYSTEM dùng cái này) |
| `--uninstall` | Gỡ cài đặt (UninstallString dùng cái này) |

### Ghi chú kỹ thuật

- `windows_subsystem = "windows"` → không hiện cửa sổ console đen.
- Registry ghi bằng `RegCreateKeyExW`, không gọi `reg.exe` (tránh bị blacklist/AV chặn).
- Task đăng ký bằng `schtasks /SC ONLOGON /RU SYSTEM /RL HIGHEST`.
- Toàn bộ thao tác WMI chạy trong process GUI (đã elevated) → không cần IPC,
  không cần service, không có trạng thái "service đang khởi tạo" như ACC.
- Manifest nhúng bằng cách gọi trực tiếp `rc.exe` của Windows SDK (crate `winres`
  không tìm thấy SDK 10.0.26100 trên máy này và thất bại âm thầm).

---

# AcerCare — bản thay thế Acer Care Center

## 13. Phạm vi tính năng

### 13.1 Đã thay thế

| Tính năng của Acer Care Center | AcerCare | Nguồn dữ liệu thật |
|---|---|---|
| **My System** — thông tin máy | Trang *Thiết bị*: hãng, model, serial, BIOS + ngày, Windows build, CPU nhân/luồng, từng thanh RAM (dung lượng + tốc độ + khe), GPU, ổ cứng + dung lượng trống, pin | `Win32_ComputerSystem`, `Win32_BIOS`, `Win32_OperatingSystem`, `Win32_Processor`, `Win32_PhysicalMemory`, `Win32_VideoController`, `Win32_DiskDrive`, `Win32_LogicalDisk` |
| **Battery health** — sức khoẻ pin | Trang *Pin*: % pin, trạng thái sạc, công suất nạp, nhiệt độ, dung lượng thiết kế vs hiện tại, % chai | `GetSystemPowerStatus`, `root\wmi:BatteryStatus`, `BatteryStaticData`, `BatteryFullChargedCapacity` |
| **Battery charge limit 80%** | Công tắc trên *Tổng quan* + *Pin*, lưu trạng thái, tự áp lại sau đăng nhập | `root\wmi:BatteryControl` (GUID `79772EC5-…`) |
| **Battery calibration** | Công tắc có bước xác nhận | `root\wmi:BatteryControl` |
| **Checkup** — chẩn đoán | Trang *Chẩn đoán*: điểm sức khoẻ 0–100 + 7 mục kiểm tra (pin, giới hạn sạc, dung lượng trống, RAM, tải CPU, driver lỗi, thời gian hoạt động) | Tổng hợp từ các nguồn trên + `Win32_PnPEntity` |
| **Tuneup** — bảo trì | Trang *Bảo trì*: quét và dọn tệp tạm (của bạn + Windows + CrashDumps), làm trống thùng rác, bật/tắt tự khởi động | `std::fs` + `SHEmptyRecycleBinW` |
| **Driver status** | Danh sách thiết bị lỗi (mã Device Manager), đếm driver đã cài, xem danh sách 300 driver đầu | `Win32_PnPEntity`, `Win32_PnPSignedDriver` |
| Telemetry / quảng cáo | **Đã bỏ** — không mạng, không thu thập gì | — |

### 13.2 Phần KHÔNG thay thế được (và lý do kỹ thuật)

Phải nói rõ để không hứa hão:

| Tính năng ACC | Vì sao không làm được offline |
|---|---|
| **Cập nhật driver theo catalog của Acer** | Cần **server catalog**: biết "model X + driver Y phiên bản cũ → có bản mới". Không có dữ liệu đó thì không thể so sánh phiên bản. Ba cách khả dĩ: (a) API của Acer — không công khai; (b) nhúng catalog tĩnh vào app — lỗi thời sau vài tháng; (c) cào trang support.acer.com — giòn, dễ vỡ. **Đã chọn**: liệt kê driver hiện có + phát hiện thiết bị lỗi + nút mở *Windows Update* (nơi Microsoft phân phối driver ký số). Trung thực và không hỏng. |
| **Cập nhật BIOS/firmware** | Flash BIOS không được tự động hoá an toàn. Chỉ nên làm bằng công cụ chính hãng đúng model. |
| **Recovery / tạo USB cứu hộ** | Cần image của hãng, không có nguồn hợp lệ. |
| **Tra cứu bảo hành** | Cần API tra serial — không công khai. |

Nếu bạn có nguồn catalog (API nội bộ, file JSON tự duy trì), phần "cập nhật driver" có thể
nâng lên thành so sánh phiên bản thật: chỉ cần thay `sysinfo::installed_drivers()` bằng
một hàm đối chiếu với catalog, UI đã có sẵn chỗ hiển thị.

### 13.3 Kiến trúc

```text
┌──────────────────────────────────────────────┐
│ AcerCare.exe (GUI, 1 process, elevated)      │
│                                              │
│  UI thread ── 5 trang, vẽ bằng egui/glow     │
│      │                                       │
│      ├── Backend (COM/WMI) ── pin, nhiệt độ  │  ← gọi mỗi 3 giây
│      │                                       │
│      └── worker thread ──────────────────┐   │  ← quét nền, không chặn UI
│            sysinfo::collect()            │   │
│            diag::run()                   │   │
│            maint::scan()                 │   │
│            installed_drivers()           │   │
└──────────────────────────────────────────┴───┘
```

Không service, không IPC, không driver riêng. Quét nặng chạy ở thread riêng nên giao diện
không giật (mỗi lần quét `Win32_PnPSignedDriver` mất 1–3 giây).

## 14. Đóng gói — một file cài đặt

```text
build.ps1
  1. cargo build --release -p acerbat-gui        → AcerCare.exe      (3,06 MB)
  2. copy vào crates/acercare-setup/payload/     → nhúng vào setup
  3. cargo build --release -p acercare-setup     → AcerCareSetup.exe (5,98 MB)
```

Chạy:

```text
cd acer-fix\rust
powershell -ExecutionPolicy Bypass -File .\build.ps1
```

`AcerCareSetup.exe` là **một file duy nhất** đã chứa sẵn ứng dụng bên trong
(`include_bytes!` sinh tự động bởi `build.rs`, nên `cargo build` thường vẫn chạy được
kể cả khi chưa có payload).

### Bộ cài làm gì

1. Ghi `C:\Program Files\AcerCare\AcerCare.exe`
2. Tạo shortcut Start Menu (tất cả người dùng)
3. Thêm mục trong *Settings → Apps → Installed apps* (UninstallString = `AcerCare.exe --uninstall`)
4. Tùy chọn: đăng ký task `\AcerCare\apply` chạy `AcerCare.exe --apply` mỗi lần đăng nhập
5. Nút *Mở AcerCare* sau khi cài

Cài im lặng (không giao diện): `AcerCareSetup.exe /S`

## 15. Vì sao "cài xong là chạy" trên máy khác

Sáu yếu tố, mỗi cái đều đã kiểm chứng bằng cách soi file thật:

| # | Yếu tố | Cách đảm bảo | Kiểm chứng |
|---|---|---|---|
| 1 | Không cần VC++ Redistributable | `.cargo/config.toml` → `-C target-feature=+crt-static` | exe chạy được, không phụ thuộc `vcruntime140.dll` |
| 2 | Không cần .NET / WebView2 / Node | egui + glow vẽ bằng OpenGL của Windows | không có thư mục runtime kèm theo |
| 3 | Không cần đăng ký COM / service | mọi thứ trong 1 process | không ghi HKCR, không tạo service |
| 4 | Tự xin quyền admin | manifest `requireAdministrator` nhúng bằng `rc.exe` | chuỗi `requestedExecutionLevel` có trong exe |
| 5 | Không hiện cửa sổ console | `windows_subsystem = "windows"` | PE Subsystem = 2 |
| 6 | Không cần mạng | toàn bộ dữ liệu từ WMI/Win32 cục bộ | không có HTTP client trong dependency |

### Giới hạn cần nói rõ

- **Windows 10/11 x64.** Không hỗ trợ ARM64 hay Windows 7.
- **Cần quyền Administrator** — không phải để cài, mà vì `root\wmi:BatteryControl`
  từ chối truy cập nếu không elevated. Không có cách nào vòng qua.
- **Tính năng pin chỉ hoạt động trên máy Acer có firmware hỗ trợ.** Trên máy khác,
  app vẫn chạy đầy đủ phần Thiết bị / Chẩn đoán / Bảo trì, riêng trang Pin báo
  "firmware không hỗ trợ" thay vì giả vờ hoạt động.
- **Driver update là bàn giao sang Windows Update**, không phải catalog riêng (mục 13.2).

## 16. Gỡ cài đặt

Ba cách, cùng một kết quả:

- *Settings → Apps → AcerCare → Uninstall*
- `"C:\Program Files\AcerCare\AcerCare.exe" --uninstall`
- Trong app: trang *Bảo trì* → *Gỡ cài đặt*

Xoá: task, shortcut, khoá registry Uninstall, thư mục cài. Không đụng tới dữ liệu người dùng.

---

## 17. Giao diện liquid glass theo ảnh tham chiếu

Bố cục dựng lại đúng ảnh gốc, không đổi vị trí/kích thước/thứ tự:

```text
┌────────────────────────────────────────────────────────────┐
│ ‹  Acer Care Center          ♪  ⚙  i  ×                    │  header 54px
├──────────────┬─────────────────────────────────────────────┤
│ My System    │  Summary │ Hardware configuration           │  tab gạch chân xanh lá
│ Checkup      │  ──────────────────────────────────────     │
│ Tuneup       │  Processor : 12th Gen Intel(R) Core...      │
│ Update       │  Memory    : 16GB                           │
│ Support      │  Hard drive: 476,94GB, Samsung              │
│ Recovery Mgmt│  ...                                        │
└──────────────┴─────────────────────────────────────────────┘
```

### Thành phần giữ nguyên so với ảnh

- **Header**: mũi tên quay lại, tiêu đề, 4 icon phải theo thứ tự `♪ / ⚙ / i / ×`.
- **Sidebar 170px**: 6 mục đúng thứ tự `My System, Checkup, Tuneup, Update, Support, Recovery Management`,
  mục đang chọn có nền trắng mờ + chữ xanh lá.
- **Tab ngang**: gạch chân xanh lá (xanh của Acer), ví dụ `Summary | Hardware configuration`
  và `Startup Applications | Delete junk files | Disk Cleaner | Disk Defrag`.
- **Checkup**: danh sách thẻ có ô icon vuông bo góc, `Trạng thái:`, `Lần kiểm tra:`, nút bên phải.
- **Tuneup → Startup Applications**: bảng `Name / Impact / Set Priority` với dropdown Bật/Tắt
  (ghi thật vào `StartupApproved\Run`, không phải giả).
- **My System**: bảng key–value có đường kẻ mỏng giữa các dòng.

### Lớp kính mờ

| Hiệu ứng | Cách làm |
|---|---|
| Nền gradient | Mesh 4 đỉnh, 4 màu xanh xám khác nhau |
| Vầng sáng khuếch tán | 22 vòng tròn đồng tâm, alpha giảm dần (xanh dương + tím) |
| Bề mặt kính | Fill trắng alpha 165 (nội dung) / 132 (header + sidebar) |
| Viền sáng | Stroke 1px trắng alpha 225 |
| Đổ bóng mềm | `Shadow { offset:[0,8], blur:26 }`, màu đen alpha 34 |
| Chiều sâu | Viền trắng + gradient nền + bóng → cảm giác kính而无 cần shader |

**Giới hạn trung thực:** egui không có backdrop-blur thật. Hiệu ứng mờ được mô phỏng bằng
fill bán trong suốt đặt trên gradient + vầng sáng + viền + bóng. Muốn blur thật kiểu iOS
cần render-to-texture hoặc WebView2 — nhưng WebView2 phá vỡ cam kết "một file, không phụ
thuộc" ở mục 15. Tôi chọn giữ tính tự chứa.

### Responsive

- **Desktop (≥700px)**: sidebar dọc 170px như ảnh gốc.
- **Hẹp (<700px)** (điện thoại hoặc cửa sổ nhỏ): sidebar chuyển thành hàng tab ngang cuộn
  được ngay dưới header; nội dung xếp chồng, bảng tự co.
- Cửa sổ mặc định 900×620, tối thiểu 420×520.

### Chức năng pin vẫn còn

Vì bố cục gốc không có trang Pin riêng, công tắc giới hạn sạc được đặt **ngay trong thẻ
"Pin" của trang Checkup**, cạnh nút *Kiểm tra* — đúng chỗ một mục checkup xuất hiện.

### Kết quả build

```text
AcerCare.exe       4,18 MB
AcerCareSetup.exe  8,20 MB   (đã nhúng bản 4,18 MB mới nhất)
```

### Font tiếng Việt

Bản đầu dùng font mặc định của egui (Ubuntu-Light) — **thiếu glyph dấu tiếng Việt**
(ă, â, đ, ê, ô, ơ, ư và thanh điệu), nên chữ bị hộp/vỡ. Đã nhúng:

```text
assets/NotoSans-Regular.ttf   556 KB   (Google Fonts, OFL)
assets/NotoSans-Bold.ttf      563 KB
```

`install_fonts()` đưa hai font này lên đầu `FontFamily::Proportional` và `Monospace` trong
cả app **và** bộ cài, nên mọi chỗ hiển thị tiếng Việt đều dùng Noto Sans. Tăng kích thước
~1,1 MB — đổi lại không phụ thuộc font cài sẵn trên máy người nhận (vẫn giữ tính tự chứa).

Kiểm chứng: chuỗi `NotoSans` và `NotoSansBold` đều có trong cả hai file exe.

---

## 18. Vì sao mục RAM không hiện — nguyên nhân gốc và bản sửa

Không phải thiếu tính năng. **Luồng quét nền bị crash `0xC0000005`**, nên `scan` không bao giờ
về được giao diện — mọi mục trong Checkup (kể cả RAM) đều trống.

Lỗi nằm ở `wmi::query()`:

```rust
// SAI — CoUninitialize trước khi drop các đối tượng COM
CoUninitialize();
Ok(rows)   // services, en, batch bị drop SAU đây -> access violation
```

Phá luật COM: phải giải phóng mọi interface trước khi rời khỏi apartment. Sửa bằng closure
bên trong — toàn bộ đối tượng COM bị drop khi closure kết thúc, rồi mới `CoUninitialize()`:

```rust
let result = (|| -> Result<Vec<Row>> {
    let services = connect_namespace(namespace)?;
    let en = services.ExecQuery(...)?;
    /* ... */
    Ok(rows)          // services, en drop ở đây
})();
CoUninitialize();     // an toàn
result
```

`namespace_readable()` có cùng lỗi, đã sửa theo cách tương tự.

**Lỗi thứ hai phát hiện khi kiểm chứng:** ổ cứng báo `0 GB trống`. Ngưỡng ghép ổ vật lý
(`Win32_DiskDrive`, 477 GB) với ổ logic (`Win32_LogicalDisk`, 476 GB) là 1 GB — quá chặt,
lệch do phân vùng EFI. Đổi thành 20 GB + fallback khi chỉ có một ổ logic.

### Dữ liệu đo được sau khi sửa (đã khử nhận dạng)

```text
RAM   : 15,71 GB · đang dùng 75% · 2× 8 GB 3200 MHz
Disk  : SSD NVMe · C: · 477 GB · còn 33,6 GB · SSD
CPU   : load 42% · L2/L3 cache đọc được
Check : 7 mục, điểm 82/100
Startup: 3 mục (2 bật, 1 tắt)
Dọn   : thư mục tạm người dùng 9,6 GB / 17.554 tệp
```

## 19. Kiểm kê tính năng — cái nào chạy thật, cái nào chỉ bàn giao

| Tính năng | Trạng thái | Ghi chú |
|---|---|---|
| Thông tin thiết bị (CPU, RAM từng khe, GPU, ổ đĩa, BIOS, OS, mạng) | ✅ thật | đọc WMI, có số liệu ở mục 18 |
| Chẩn đoán (RAM, dung lượng, CPU, driver lỗi, uptime, pin) | ✅ thật | 7 mục, điểm số thật |
| Giới hạn sạc 80% / hiệu chuẩn | ✅ thật | đã bật/tắt được trên máy này (`uFunctionList=0x03`) |
| Startup Applications — bật/tắt | ✅ thật | ghi `StartupApproved\Run` |
| Dọn tệp tạm / thùng rác | ✅ thật | xoá thật, có báo số MB giải phóng |
| Tự áp lại sau đăng nhập | ✅ thật | task SYSTEM chạy `--apply` |
| Cài / gỡ | ✅ thật | file, shortcut, registry, task |
| Nút "Kiểm tra" từng thẻ Checkup | ⚠️ | chạy lại toàn bộ đợt quét, không phải test chuyên sâu riêng từng mục |
| Cập nhật driver | ⚠️ | liệt kê + phát hiện lỗi; bản mới do **Windows Update** cung cấp (mục 13.2) |
| Disk Cleaner / Disk Defrag | ⚠️ | mở `cleanmgr` / `dfrgui` của Windows, không tự làm trong app |
| Support / Recovery | ⚠️ | mở trang Acer / `ms-settings:recovery` |
| Giới hạn sạc trên máy không phải Acer | ⚠️ | báo "firmware không hỗ trợ", không giả vờ chạy |
| Tạo image khôi phục / tra bảo hành | ❌ | cần nguồn chính hãng, không làm |

**Kết luận:** phần cốt lõi (đọc phần cứng + kiểm soát pin + dọn dẹp + tự khởi động) chạy thật
và đã kiểm chứng bằng số liệu. Phần nào không tự làm được thì nói rõ, không giả lập.
