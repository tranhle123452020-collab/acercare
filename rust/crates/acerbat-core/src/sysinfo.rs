//! Thông tin thiết bị — đọc từ WMI + Win32 API (đều là nguồn cục bộ, không mạng).

use crate::wmi::{query, Row};
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};

#[derive(Debug, Clone, Default)]
pub struct DiskInfo {
    pub model: String,
    pub letter: String,
    pub total_gb: f64,
    pub free_gb: f64,
    pub status: String,
    /// "SSD" / "HDD" / "" nếu không xác định
    pub kind: String,
}

#[derive(Debug, Clone, Default)]
pub struct BatteryInfo {
    pub name: String,
    pub design_mwh: u32,
    pub full_mwh: u32,
}

impl BatteryInfo {
    /// Độ chai (%) = 100 - full/design*100
    pub fn wear_pct(&self) -> Option<f32> {
        if self.design_mwh == 0 || self.full_mwh == 0 {
            return None;
        }
        let ratio = self.full_mwh as f32 / self.design_mwh as f32;
        Some(((1.0 - ratio) * 100.0).clamp(0.0, 100.0))
    }

    pub fn health_pct(&self) -> Option<f32> {
        self.wear_pct().map(|w| 100.0 - w)
    }
}

#[derive(Debug, Clone, Default)]
pub struct DeviceInfo {
    pub hostname: String,
    pub user: String,
    pub manufacturer: String,
    pub model: String,
    pub serial: String,
    pub bios_version: String,
    pub bios_date: String,
    pub os_name: String,
    pub os_build: String,
    pub os_arch: String,
    pub cpu_name: String,
    pub cpu_cores: u32,
    pub cpu_threads: u32,
    pub cpu_load: u32,
    pub cpu_l2_kb: u32,
    pub cpu_l3_kb: u32,
    pub domain: String,
    pub network: String,
    pub mem_type: String,
    pub ram_total_gb: f64,
    pub ram_used_pct: f32,
    pub ram_modules: Vec<String>,
    pub gpus: Vec<String>,
    pub disks: Vec<DiskInfo>,
    pub battery: Option<BatteryInfo>,
    pub uptime_secs: u64,
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / 1024.0 / 1024.0 / 1024.0
}

/// Mã `SMBIOSMemoryType` -> tên chuẩn.
fn mem_type_name(code: u32) -> &'static str {
    match code {
        20 => "DDR",
        21 => "DDR2",
        22 => "DDR2 FB-DIMM",
        24 => "DDR3",
        26 => "DDR4",
        34 => "DDR5",
        35 => "LPDDR4",
        36 => "LPDDR5",
        _ => "—",
    }
}

fn first(namespace: &str, wql: &str) -> Row {
    let res = query(namespace, wql);
    let row = res
        .ok()
        .and_then(|mut v| {
            if v.is_empty() {
                None
            } else {
                let r = v.remove(0);
                Some(r)
            }
        })
        .unwrap_or_default();
    row
}

/// Rút gọn ngày CIM `20260609000000.000000+420` -> `09/06/2026`
fn cim_date(s: &str) -> String {
    if s.len() < 8 {
        return s.to_string();
    }
    let y = &s[0..4];
    let m = &s[4..6];
    let d = &s[6..8];
    format!("{d}/{m}/{y}")
}

pub fn collect() -> DeviceInfo {
    let mut info = DeviceInfo {
        hostname: std::env::var("COMPUTERNAME").unwrap_or_default(),
        user: std::env::var("USERNAME").unwrap_or_default(),
        ..Default::default()
    };

    // --- Hệ thống
    let cs = first("ROOT\\CIMV2", "SELECT * FROM Win32_ComputerSystem");
    info.manufacturer = cs.s("Manufacturer").unwrap_or_default();
    info.model = cs.s("Model").unwrap_or_default();

    let bios = first("ROOT\\CIMV2", "SELECT * FROM Win32_BIOS");
    info.serial = bios.s("SerialNumber").unwrap_or_default();
    info.bios_version = bios.s("SMBIOSBIOSVersion").unwrap_or_default();
    info.bios_date = bios.s("ReleaseDate").map(|d| cim_date(&d)).unwrap_or_default();

    let os = first("ROOT\\CIMV2", "SELECT * FROM Win32_OperatingSystem");
    info.os_name = os.s("Caption").unwrap_or_default();
    info.os_build = os.s("BuildNumber").unwrap_or_default();
    info.os_arch = os.s("OSArchitecture").unwrap_or_default();

    // --- CPU
    let cpu = first("ROOT\\CIMV2", "SELECT * FROM Win32_Processor");
    info.cpu_name = cpu
        .s("Name")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    info.cpu_cores = cpu.u32("NumberOfCores").unwrap_or(0);
    info.cpu_threads = cpu.u32("NumberOfLogicalProcessors").unwrap_or(0);
    info.cpu_load = cpu.u32("LoadPercentage").unwrap_or(0);
    info.cpu_l2_kb = cpu.u32("L2CacheSize").unwrap_or(0);
    info.cpu_l3_kb = cpu.u32("L3CacheSize").unwrap_or(0);
    info.domain = cs.s("Domain").unwrap_or_default();

    // Card mạng vật lý đang bật
    info.network = query(
        "ROOT\\CIMV2",
        "SELECT * FROM Win32_NetworkAdapter WHERE PhysicalAdapter=TRUE",
    )
    .unwrap_or_default()
    .into_iter()
    .find(|r| r.bool("NetEnabled").unwrap_or(false))
    .and_then(|r| r.s("Name"))
    .unwrap_or_default();

    // --- RAM
    unsafe {
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut mem).is_ok() {
            info.ram_total_gb = gb(mem.ullTotalPhys);
            info.ram_used_pct = mem.dwMemoryLoad as f32;
        }
        info.uptime_secs = GetTickCount64() / 1000;
    }

    let mut mem_type = String::new();
    let modules: Vec<String> = query("ROOT\\CIMV2", "SELECT * FROM Win32_PhysicalMemory")
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            let cap = r.u64("Capacity").map(gb).unwrap_or(0.0);
            let speed = r.u32("Speed").unwrap_or(0);
            let slot = r.s("DeviceLocator").unwrap_or_default();
            if mem_type.is_empty() {
                if let Some(t) = r.u32("SMBIOSMemoryType") {
                    mem_type = mem_type_name(t).to_string();
                }
            }
            format!("{:.0} GB  {speed} MHz  {slot}", cap)
        })
        .collect();
    info.ram_modules = modules;
    info.mem_type = mem_type;

    // --- GPU
    info.gpus = query("ROOT\\CIMV2", "SELECT * FROM Win32_VideoController")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| r.s("Name"))
        .collect();

    // --- Ổ đĩa
    let logical: Vec<Row> = query(
        "ROOT\\CIMV2",
        "SELECT * FROM Win32_LogicalDisk WHERE DriveType=3",
    )
    .unwrap_or_default();

    info.disks = query("ROOT\\CIMV2", "SELECT * FROM Win32_DiskDrive")
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            let mut d = DiskInfo {
                model: r.s("Model").unwrap_or_default(),
                status: r.s("Status").unwrap_or_default(),
                ..Default::default()
            };
            if let Some(size) = r.u64("Size") {
                d.total_gb = gb(size);
            }
            // Ghép ổ vật lý với ổ logic đầu tiên còn trống thông tin
            // Ổ vật lý lớn hơn ổ logic do phần vùng EFI/recovery (~1-2 GB),
            // nên cần ngưỡng rộng. Nếu chỉ có một ổ logic thì ghép luôn.
            if let Some(l) = logical
                .iter()
                .find(|l| {
                    l.u64("Size")
                        .map(|s| (gb(s) - d.total_gb).abs() < 20.0)
                        .unwrap_or(false)
                })
                .or_else(|| if logical.len() == 1 { logical.first() } else { None })
            {
                d.letter = l.s("DeviceID").unwrap_or_default();
                d.free_gb = l.u64("FreeSpace").map(gb).unwrap_or(0.0);
            }
            d
        })
        .collect();

    // SSD hay HDD: MSFT_PhysicalDisk (MediaType 3=HDD, 4=SSD, 5=SCM)
    if let Ok(phys) = query("ROOT\\Microsoft\\Windows\\Storage", "SELECT * FROM MSFT_PhysicalDisk") {
        for d in info.disks.iter_mut() {
            let short = d.model.split_whitespace().next().unwrap_or("").to_string();
            if short.is_empty() {
                continue;
            }
            if let Some(p) = phys
                .iter()
                .find(|p| p.s("FriendlyName").map(|n| n.contains(&short)).unwrap_or(false))
            {
                d.kind = match p.u32("MediaType") {
                    Some(3) => "HDD".into(),
                    Some(4) => "SSD".into(),
                    Some(5) => "SCM".into(),
                    _ => String::new(),
                };
            }
        }
    }

    // --- Pin
    let bat = first("ROOT\\CIMV2", "SELECT * FROM Win32_Battery");
    let design = query("ROOT\\WMI", "SELECT * FROM BatteryStaticData")
        .ok()
        .and_then(|v| v.first().and_then(|r| r.u32("DesignedCapacity")))
        .or_else(|| bat.u32("DesignCapacity"))
        .unwrap_or(0);
    let full = query("ROOT\\WMI", "SELECT * FROM BatteryFullChargedCapacity")
        .ok()
        .and_then(|v| v.first().and_then(|r| r.u32("FullChargedCapacity")))
        .unwrap_or(0);

    if design > 0 || !bat.s("Name").unwrap_or_default().is_empty() {
        info.battery = Some(BatteryInfo {
            name: bat.s("Name").unwrap_or_else(|| "Pin".into()),
            design_mwh: design,
            full_mwh: full,
        });
    }

    info
}

/// Số thiết bị đang có lỗi driver (Device Manager báo vàng).
pub fn problem_devices() -> Vec<(String, u32)> {
    query("ROOT\\CIMV2", "SELECT * FROM Win32_PnPEntity")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| {
            let code = r.u32("ConfigManagerErrorCode").unwrap_or(0);
            if code != 0 {
                Some((r.s("Name").unwrap_or_else(|| "Không rõ".into()), code))
            } else {
                None
            }
        })
        .collect()
}

/// Danh sách driver đã cài (tên + phiên bản), sắp xếp theo tên.
pub fn installed_drivers() -> Vec<(String, String, String)> {
    query("ROOT\\CIMV2", "SELECT * FROM Win32_PnPSignedDriver")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| {
            let name = r.s("DeviceName")?;
            let ver = r.s("DriverVersion").unwrap_or_default();
            let date = r.s("DriverDate").map(|d| cim_date(&d)).unwrap_or_default();
            Some((name, ver, date))
        })
        .collect()
}
