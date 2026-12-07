//! Lớp giao tiếp phần cứng: ACPI-WMI của Acer.
//!
//! ## Đã xác minh trên máy thật (Acer Nitro AN515-58, BIOS V2.21, Win11 26300)
//!
//! ```text
//! Namespace : root\wmi
//! Class     : BatteryControl          ("Class used to control smart battery, Version 2.86")
//! Qualifier : dynamic, provider=WmiProv, guid={79772EC5-04B1-4bfd-843C-61E7F77B6CC9}
//! Key prop  : InstanceName (string), Active (boolean)
//! ```
//!
//! GUID này khớp chính xác với driver Linux `acer-wmi-battery` → cùng một khối firmware.
//!
//! ## Chữ ký method (lấy trực tiếp từ WMI trên máy)
//!
//! ```text
//! GetBatteryHealthControlStatus(
//!     in  uBatteryNo     : UInt8
//!     in  uFunctionQuery : UInt8
//!     in  uReserved      : UInt8Array
//!     out uFunctionList  : UInt8
//!     out uFunctionStatus: UInt8Array   (5 phần tử)
//!     out uReturn        : UInt8Array   (2 phần tử)
//! )
//!
//! SetBatteryHealthControl(
//!     in  uBatteryNo     : UInt8        (1 = pin chính)
//!     in  uFunctionMask  : UInt8        (1 = health mode, 2 = calibration)
//!     in  uFunctionStatus: UInt8        (0/1)
//!     in  uReservedIn    : UInt8Array
//!     out uReservedOut   : UInt16
//!     out uReturn        : UInt16       (0 = OK)
//! )
//!
//! GetBattInfoInterface(
//!     in  uBatteryInfoIndex : UInt32    (8 = nhiệt độ, 0.1 °K)
//!     in  uBatteryNo        : UInt32
//!     out uReturn           : UInt32
//! )
//! ```
//!
//! ## Điểm cực kỳ quan trọng
//! Truy cập class này **yêu cầu quyền Administrator**. Process thường nhận
//! `Access denied` (0x80041003) ngay ở bước query instance. Đây chính là
//! lý do Care Center ẩn mục giới hạn pin khi tiến trình nền của nó không chạy
//! với token elevated.
//!
//! ## Vì sao phải dùng instance path
//! `BatteryControl` là class `dynamic` có instance (không phải singleton `=@`).
//! Phải enumerate để lấy `__PATH` rồi `ExecMethod` trên instance đó.
//!
//! ## Vì sao KHÔNG dùng `?` trên `windows_core::Error`
//! Chuyển `windows_core::Error` sang `anyhow::Error` rồi format chuỗi làm
//! **crash 0xC0000005** trên máy này (lỗi trong Display của error mang
//! IErrorInfo/BSTR). Vì vậy mọi lỗi COM đều được đổi thành chuỗi HRESULT
//! ngay tại chỗ gọi, qua `werr()`.

use anyhow::{anyhow, bail, Context, Result};
use std::ffi::c_void;
use windows::core::{BSTR, PCWSTR, VARIANT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, SAFEARRAY,
};
use windows::Win32::System::Ole::{
    SafeArrayCreateVector, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
    SafeArrayPutElement,
};
use windows::Win32::System::Variant::{
    VariantClear, VT_ARRAY, VT_BOOL, VT_BSTR, VT_I4, VT_UI1, VT_UI2, VT_UI4, VT_UI8,
};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemContext, IWbemLocator, IWbemServices, WbemLocator, WBEM_GENERIC_FLAG_TYPE,
};

use crate::model::{
    Capabilities, FeatureState, ACER_BATTERY_INDEX, FUNC_CALIBRATION, FUNC_HEALTH_MODE,
};

/// Đổi lỗi COM thành `anyhow::Error` chỉ chứa HRESULT — tránh crash khi format.
fn werr(what: &str, e: &windows::core::Error) -> anyhow::Error {
    anyhow!("{what} (HRESULT 0x{:08X})", e.code().0 as u32)
}

/// "Bản đồ" phần cứng. Có thể ghi đè qua `state.json` nếu model khác.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct HwProfile {
    pub namespace: String,
    pub class: String,
    pub get_status: String,
    pub set_method: String,
    pub get_info: String,
}

impl Default for HwProfile {
    fn default() -> Self {
        Self {
            namespace: "ROOT\\WMI".into(),
            class: "BatteryControl".into(),
            get_status: "GetBatteryHealthControlStatus".into(),
            set_method: "SetBatteryHealthControl".into(),
            get_info: "GetBattInfoInterface".into(),
        }
    }
}

/// Tham số đầu vào: byte đơn, u32, hoặc mảng byte (cho các trường `uReserved*`).
#[derive(Debug, Clone, Copy)]
pub enum Param<'a> {
    U8(u8),
    U32(u32),
    Bytes(&'a [u8]),
}

/// Giá trị đọc ra từ WMI.
#[derive(Debug, Clone)]
pub enum Prop {
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
    Bool(bool),
    Bytes(Vec<u8>),
    Str(String),
}

/// Một dòng kết quả WMI (tên thuộc tính -> giá trị).
#[derive(Debug, Clone, Default)]
pub struct Row(pub Vec<(String, Prop)>);

impl Row {
    pub fn get(&self, name: &str) -> Option<&Prop> {
        self.0
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, p)| p)
    }

    pub fn s(&self, name: &str) -> Option<String> {
        match self.get(name)? {
            Prop::Str(v) if !v.is_empty() => Some(v.clone()),
            Prop::Str(_) => None,
            Prop::U32(v) => Some(v.to_string()),
            Prop::U64(v) => Some(v.to_string()),
            _ => None,
        }
    }

    pub fn u64(&self, name: &str) -> Option<u64> {
        match self.get(name)? {
            Prop::U8(v) => Some(*v as u64),
            Prop::U16(v) => Some(*v as u64),
            Prop::U32(v) => Some(*v as u64),
            Prop::U64(v) => Some(*v),
            Prop::Bool(v) => Some(*v as u64),
            Prop::Str(s) => s.trim().parse().ok(),
            Prop::Bytes(_) => None,
        }
    }

    pub fn u32(&self, name: &str) -> Option<u32> {
        self.u64(name).map(|v| v as u32)
    }

    pub fn bool(&self, name: &str) -> Option<bool> {
        match self.get(name)? {
            Prop::Bool(v) => Some(*v),
            Prop::U8(v) => Some(*v != 0),
            Prop::U32(v) => Some(*v != 0),
            Prop::U64(v) => Some(*v != 0),
            Prop::Str(s) => Some(s.eq_ignore_ascii_case("true") || s == "1"),
            _ => None,
        }
    }
}

/// Chạy một truy vấn WQL và trả về tất cả dòng.
///
/// Dùng cho mọi namespace (`ROOT\CIMV2` cho phần cứng, `ROOT\WMI` cho pin).
pub fn query(namespace: &str, wql: &str) -> Result<Vec<Row>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        // QUAN TRỌNG: mọi đối tượng COM phải được release TRƯỚC CoUninitialize.
        // Nếu gọi CoUninitialize sớm rồi mới drop `services`/`en`, process sẽ
        // crash 0xC0000005 ngay khi hàm trả về.
        let result = (|| -> Result<Vec<Row>> {
            let services = connect_namespace(namespace)?;

            let en = services
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from(wql),
                    WBEM_GENERIC_FLAG_TYPE(0),
                    None::<&IWbemContext>,
                )
                .map_err(|e| werr("ExecQuery", &e))?;

            let mut rows = Vec::new();
            loop {
                let mut batch: [Option<IWbemClassObject>; 8] = Default::default();
                let mut got = 0u32;
                let hr = en.Next(-1, &mut batch, &mut got);
                if hr.is_err() || got == 0 {
                    break;
                }
                for obj in batch.iter().take(got as usize).flatten() {
                    rows.push(Row(read_props(obj).unwrap_or_default()));
                }
                if (got as usize) < batch.len() {
                    break;
                }
            }
            Ok(rows)
        })();

        CoUninitialize();
        result
    }
}

struct ComGuard;

impl Drop for ComGuard {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub struct Backend {
    services: IWbemServices,
    profile: HwProfile,
    instance_path: String,
    _com: ComGuard,
}

impl Backend {
    pub fn open(profile: HwProfile) -> Result<Self> {
        // RPC_E_CHANGED_MODE (thread đã init kiểu khác) không phải lỗi chí mạng.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let com = ComGuard;

        let services = unsafe { connect_namespace(&profile.namespace) }?;

        let instance_path = unsafe { find_instance(&services, &profile.class) }.with_context(|| {
            format!(
                "không lấy được instance của {}. \
                 Nếu HRESULT là 0x80041003 -> cần chạy bằng quyền Administrator.",
                profile.class
            )
        })?;

        Ok(Backend {
            services,
            profile,
            instance_path,
            _com: com,
        })
    }

    pub fn profile(&self) -> &HwProfile {
        &self.profile
    }

    pub fn instance_path(&self) -> &str {
        &self.instance_path
    }

    /// Đọc khả năng + trạng thái hiện tại.
    ///
    /// Ghép theo **tên property**, không theo thứ tự byte thô — vì thứ tự
    /// enumeration của WMI không đảm bảo trùng layout buffer của firmware.
    pub fn status(&self) -> Result<Capabilities> {
        let out = self.exec(
            &self.profile.get_status,
            &[
                ("uBatteryNo", Param::U8(ACER_BATTERY_INDEX)),
                ("uFunctionQuery", Param::U8(0x01)),
                ("uReserved", Param::Bytes(&[0, 0])),
            ],
        )?;

        let find = |name: &str| -> Option<&Prop> {
            out.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, p)| p)
        };

        let list = match find("uFunctionList") {
            Some(Prop::U8(v)) => *v,
            Some(Prop::U32(v)) => *v as u8,
            _ => bail!("firmware không trả về uFunctionList"),
        };

        let status = match find("uFunctionStatus") {
            Some(Prop::Bytes(b)) => b.clone(),
            _ => bail!("firmware không trả về uFunctionStatus"),
        };

        Ok(Capabilities {
            health_mode: FeatureState::from_flag(
                list & FUNC_HEALTH_MODE != 0,
                *status.first().unwrap_or(&0),
            ),
            calibration: FeatureState::from_flag(
                list & FUNC_CALIBRATION != 0,
                *status.get(1).unwrap_or(&0),
            ),
            function_list: list,
        })
    }

    /// Ảnh chụp toàn bộ trạng thái pin cho GUI.
    pub fn snapshot(&self) -> Result<crate::model::Snapshot> {
        let caps = self.status()?;
        let sys = crate::sys::power();
        Ok(crate::model::Snapshot {
            caps,
            percent: sys.map(|s| s.percent).unwrap_or(0),
            ac_online: sys.map(|s| s.ac_online).unwrap_or(false),
            charging: sys.map(|s| s.charging).unwrap_or(false),
            rate_mw: self.battery_status_u32("ChargeRate"),
            temp_c: self.battery_temperature_c().ok(),
        })
    }

    /// Đọc một thuộc tính số từ `BatteryStatus` (lớp chuẩn của Windows).
    fn battery_status_u32(&self, prop: &str) -> Option<u32> {
        unsafe {
            let en = self
                .services
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from(format!("SELECT {prop} FROM BatteryStatus").as_str()),
                    WBEM_GENERIC_FLAG_TYPE(0),
                    None::<&IWbemContext>,
                )
                .ok()?;

            let mut objs = [None];
            let mut n = 0u32;
            if en.Next(-1, &mut objs, &mut n).is_err() || n == 0 {
                return None;
            }
            let obj = objs[0].as_ref()?;
            for (k, p) in read_props(obj).ok()? {
                if k.eq_ignore_ascii_case(prop) {
                    if let Prop::U32(v) = p {
                        return Some(v);
                    }
                }
            }
            None
        }
    }

    /// Bật/tắt giới hạn sạc 80%.
    pub fn set_health_mode(&self, on: bool) -> Result<()> {
        self.set_function(FUNC_HEALTH_MODE, on)
    }

    /// Bật/tắt hiệu chuẩn pin (xả–sạc 1 chu kỳ, mất vài giờ).
    pub fn set_calibration(&self, on: bool) -> Result<()> {
        self.set_function(FUNC_CALIBRATION, on)
    }

    fn set_function(&self, mask: u8, on: bool) -> Result<()> {
        let out = self.exec(
            &self.profile.set_method,
            &[
                ("uBatteryNo", Param::U8(ACER_BATTERY_INDEX)),
                ("uFunctionMask", Param::U8(mask)),
                ("uFunctionStatus", Param::U8(u8::from(on))),
                ("uReservedIn", Param::Bytes(&[0, 0, 0, 0, 0])),
            ],
        )?;

        let rc = out
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("uReturn"))
            .map(|(_, p)| p)
            .ok_or_else(|| anyhow!("firmware không trả về uReturn"))?;

        let code = match rc {
            Prop::U16(v) => *v,
            Prop::U8(v) => *v as u16,
            Prop::U32(v) => *v as u16,
            _ => 0,
        };
        if code != 0 {
            bail!("firmware từ chối lệnh (uReturn = {code})");
        }
        Ok(())
    }

    /// Nhiệt độ pin (°C).
    ///
    /// Thử method của hãng trước (`GetBattInfoInterface`, index 8). Một số
    /// firmware trả `0x80041005` cho method này, nên có fallback sang
    /// `BatteryStatus.Temperature` của Windows (cùng đơn vị 0,1 °K).
    pub fn battery_temperature_c(&self) -> Result<f32> {
        match self.vendor_temperature_c() {
            Ok(t) => Ok(t),
            Err(vendor_err) => self
                .fallback_temperature_c()
                .with_context(|| format!("method của hãng thất bại ({vendor_err:#})")),
        }
    }

    fn vendor_temperature_c(&self) -> Result<f32> {
        let out = self.exec(
            &self.profile.get_info,
            &[
                ("uBatteryInfoIndex", Param::U32(0x08)),
                ("uBatteryNo", Param::U32(ACER_BATTERY_INDEX as u32)),
            ],
        )?;

        for (_, p) in &out {
            let raw = match p {
                Prop::U32(v) => Some(*v),
                Prop::U16(v) => Some(*v as u32),
                Prop::U8(v) => Some(*v as u32),
                _ => None,
            };
            if let Some(raw) = raw {
                return Ok((raw as f32 - 2731.0) / 10.0);
            }
        }
        bail!("không đọc được nhiệt độ từ firmware")
    }

    /// Đọc `BatteryStatus.Temperature` — lớp chuẩn của Windows, không cần method hãng.
    fn fallback_temperature_c(&self) -> Result<f32> {
        unsafe {
            let en = self
                .services
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT Temperature FROM BatteryStatus"),
                    WBEM_GENERIC_FLAG_TYPE(0),
                    None::<&IWbemContext>,
                )
                .map_err(|e| werr("ExecQuery BatteryStatus", &e))?;

            let mut objs = [None];
            let mut n = 0u32;
            let hr = en.Next(-1, &mut objs, &mut n);
            if hr.is_err() || n == 0 {
                bail!("không có instance BatteryStatus");
            }
            let obj = objs[0]
                .as_ref()
                .ok_or_else(|| anyhow!("instance BatteryStatus rỗng"))?;

            for (k, p) in read_props(obj)? {
                if k.eq_ignore_ascii_case("Temperature") {
                    if let Prop::U32(v) = p {
                        return Ok((v as f32 - 2731.0) / 10.0);
                    }
                }
            }
            bail!("BatteryStatus không có thuộc tính Temperature")
        }
    }

    // ---------------------------------------------------------------- core

    /// Gọi WMI method trên instance. Tham số gán **theo tên** (đã xác minh),
    /// nhờ vậy không phụ thuộc thứ tự khai báo trong MOF.
    fn exec(&self, method: &str, args: &[(&str, Param)]) -> Result<Vec<(String, Prop)>> {
        unsafe {
            let mut class_opt: Option<IWbemClassObject> = None;
            self.services
                .GetObject(
                    &BSTR::from(self.profile.class.as_str()),
                    WBEM_GENERIC_FLAG_TYPE(0),
                    None::<&IWbemContext>,
                    Some(&mut class_opt),
                    None,
                )
                .map_err(|e| werr(&format!("GetObject {}", self.profile.class), &e))?;
            let class = class_opt.ok_or_else(|| anyhow!("class rỗng"))?;

            let method_w = wide(method);
            let mut in_sig: Option<IWbemClassObject> = None;
            class
                .GetMethod(
                    PCWSTR(method_w.as_ptr()),
                    0,
                    &mut in_sig,
                    std::ptr::null_mut(),
                )
                .map_err(|e| werr(&format!("GetMethod {method}"), &e))?;

            let in_sig =
                in_sig.ok_or_else(|| anyhow!("method {method} không khai báo in-params"))?;
            let params = in_sig
                .SpawnInstance(0)
                .map_err(|e| werr("SpawnInstance", &e))?;

            for (name, value) in args {
                match value {
                    Param::U8(v) => put_u8(&params, name, *v)?,
                    Param::U32(v) => put_u32(&params, name, *v)?,
                    Param::Bytes(b) => put_bytes(&params, name, b)?,
                }
            }

            let mut out: Option<IWbemClassObject> = None;
            self.services
                .ExecMethod(
                    &BSTR::from(self.instance_path.as_str()),
                    &BSTR::from(method),
                    WBEM_GENERIC_FLAG_TYPE(0),
                    None::<&IWbemContext>,
                    &params,
                    Some(&mut out),
                    None,
                )
                .map_err(|e| werr(&format!("ExecMethod {method}"), &e))?;

            let out = out.ok_or_else(|| anyhow!("{method} không trả về output"))?;
            read_props(&out)
        }
    }
}

// ------------------------------------------------------------- COM helpers


/// Enumerate instance của class và trả về `__PATH` của instance đầu tiên.
unsafe fn find_instance(services: &IWbemServices, class: &str) -> Result<String> {
    let wql = format!("SELECT * FROM {class}");
    let query = services
        .ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(wql.as_str()),
            WBEM_GENERIC_FLAG_TYPE(0),
            None::<&IWbemContext>,
        )
        .map_err(|e| werr("ExecQuery", &e))?;

    let mut objects = [None];
    let mut returned = 0u32;
    let hr = query.Next(-1, &mut objects, &mut returned);
    if hr.is_err() {
        bail!("IEnumWbemClassObject::Next thất bại (0x{:08X})", hr.0 as u32);
    }
    if returned == 0 {
        bail!("class {class} không có instance nào");
    }

    let obj = objects[0]
        .as_ref()
        .ok_or_else(|| anyhow!("instance rỗng"))?;

    let mut var = VARIANT::default();
    let mut path = String::new();
    let path_w = wide("__PATH");
    if obj
        .Get(PCWSTR(path_w.as_ptr()), 0, &mut var, None, None)
        .is_ok()
    {
        if let Prop::Str(s) = variant_to_prop(&var) {
            path = s;
        }
    }
    let _ = VariantClear(&mut var);

    if path.is_empty() {
        bail!("không đọc được __PATH của {class}");
    }
    Ok(path)
}

unsafe fn read_props(obj: &IWbemClassObject) -> Result<Vec<(String, Prop)>> {
    obj.BeginEnumeration(0)
        .map_err(|e| werr("BeginEnumeration", &e))?;
    let mut out = Vec::new();
    loop {
        let mut name = BSTR::new();
        let mut var = VARIANT::default();
        let mut cim_type = 0i32;
        let mut flavor = 0i32;

        let ok = obj
            .Next(0, &mut name, &mut var, &mut cim_type, &mut flavor)
            .is_ok();

        if !ok || name.is_empty() {
            let _ = VariantClear(&mut var);
            break;
        }

        let prop = variant_to_prop(&var);
        let _ = VariantClear(&mut var);
        out.push((name.to_string(), prop));
    }
    let _ = obj.EndEnumeration();
    Ok(out)
}

unsafe fn put_u8(obj: &IWbemClassObject, name: &str, value: u8) -> Result<()> {
    let var = VARIANT::from(value);
    let n = wide(name);
    obj.Put(PCWSTR(n.as_ptr()), 0, &var, 0)
        .map_err(|e| werr(&format!("Put {name}"), &e))?;
    Ok(())
}

unsafe fn put_u32(obj: &IWbemClassObject, name: &str, value: u32) -> Result<()> {
    let var = VARIANT::from(value);
    let n = wide(name);
    obj.Put(PCWSTR(n.as_ptr()), 0, &var, 0)
        .map_err(|e| werr(&format!("Put {name}"), &e))?;
    Ok(())
}

/// `windows` 0.58 không có constructor cho VARIANT chứa mảng byte, nên ghi
/// thẳng qua struct có layout tương đương (`VT_ARRAY | VT_UI1` + SAFEARRAY).
#[repr(C)]
struct VtShadow {
    vt: u16,
    reserved: [u16; 3],
    val: VtVal,
}

#[repr(C)]
union VtVal {
    parray: *mut SAFEARRAY,
    _pad: [u8; 16],
}

unsafe fn put_bytes(obj: &IWbemClassObject, name: &str, bytes: &[u8]) -> Result<()> {
    debug_assert_eq!(
        std::mem::size_of::<VtShadow>(),
        std::mem::size_of::<VARIANT>(),
        "VtShadow phải cùng kích thước VARIANT"
    );

    let sa = SafeArrayCreateVector(VT_UI1, 0, bytes.len() as u32);
    if sa.is_null() {
        bail!("SafeArrayCreateVector thất bại");
    }
    for (i, b) in bytes.iter().enumerate() {
        SafeArrayPutElement(sa, &(i as i32), b as *const u8 as *const c_void)
            .map_err(|e| werr(&format!("SafeArrayPutElement {name}[{i}]"), &e))?;
    }

    let mut var = VARIANT::default();
    {
        let p = &mut var as *mut VARIANT as *mut VtShadow;
        (*p).vt = VT_ARRAY.0 | VT_UI1.0;
        (*p).val = VtVal { parray: sa };
    }

    let n = wide(name);
    obj.Put(PCWSTR(n.as_ptr()), 0, &var, 0)
        .map_err(|e| werr(&format!("Put {name}"), &e))?;
    // Không VariantClear ở đây: WMI đã copy dữ liệu.
    Ok(())
}

unsafe fn variant_to_prop(var: &VARIANT) -> Prop {
    let raw = var.as_raw();
    let vt = raw.Anonymous.Anonymous.vt;
    let v = raw.Anonymous.Anonymous.Anonymous;

    if vt == VT_UI1.0 {
        return Prop::U8(v.bVal);
    }
    if vt == VT_UI2.0 {
        return Prop::U16(v.uiVal);
    }
    if vt == VT_UI4.0 {
        return Prop::U32(v.ulVal);
    }
    if vt == VT_I4.0 {
        return Prop::U32(v.lVal as u32);
    }
    if vt == VT_UI8.0 {
        return Prop::U64(v.ullVal);
    }
    if vt == VT_BOOL.0 {
        return Prop::Bool(v.boolVal != 0);
    }
    if vt == VT_BSTR.0 {
        return BSTR::try_from(var)
            .map(|b| Prop::Str(b.to_string()))
            .unwrap_or_else(|_| Prop::Str(String::new()));
    }
    if vt == (VT_ARRAY.0 | VT_UI1.0) {
        let sa = v.parray;
        if sa.is_null() {
            return Prop::Bytes(Vec::new());
        }
        let sa = sa as *const SAFEARRAY;
        let lo = SafeArrayGetLBound(sa, 1).unwrap_or(0);
        let hi = SafeArrayGetUBound(sa, 1).unwrap_or(-1);
        let mut bytes = Vec::with_capacity((hi - lo + 1).max(0) as usize);
        for i in lo..=hi {
            let mut b: u8 = 0;
            if SafeArrayGetElement(sa, &i, &mut b as *mut u8 as *mut c_void).is_ok() {
                bytes.push(b);
            }
        }
        return Prop::Bytes(bytes);
    }
    Prop::Bytes(Vec::new())
}

/// Chuỗi UTF-16 kết thúc bằng NUL, sống trong scope gọi.
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Kết nối một namespace WMI và **đặt proxy blanket**.
///
/// `CoSetProxyBlanket` là bước bắt buộc khi dùng WMI qua COM thuần. Thiếu nó,
/// mọi lệnh (kể cả trên `Win32_OperatingSystem`) trả `0x80041003 Access denied`
/// — đây chính là lỗi đã gặp và mất khá lâu để tìm ra.
unsafe fn connect_namespace(namespace: &str) -> Result<IWbemServices> {
    let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
        .map_err(|e| werr("CoCreateInstance(WbemLocator)", &e))?;

    let services: IWbemServices = locator
        .ConnectServer(
            &BSTR::from(namespace),
            &BSTR::new(),
            &BSTR::new(),
            &BSTR::new(),
            0,
            &BSTR::new(),
            None::<&IWbemContext>,
        )
        .map_err(|e| werr(&format!("ConnectServer {namespace}"), &e))?;

    CoSetProxyBlanket(
        &services,
        10, // RPC_C_AUTHN_WINNT
        0,  // RPC_C_AUTHZ_NONE
        None::<&PCWSTR>,
        RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
        None,
        EOAC_NONE,
    )
    .map_err(|e| werr("CoSetProxyBlanket", &e))?;

    Ok(services)
}

/// Kiểm tra quyền truy cập WMI nói chung (không liên quan tới pin).
///
/// Đọc `BatteryStatus` — lớp ai cũng đọc được. Nếu lớp này đọc được mà
/// `BatteryControl` không, thì nguyên nhân là thiếu quyền admin, không phải
/// WMI hỏng.
pub fn namespace_readable(namespace: &str) -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        let ok = (|| -> Result<()> {
            let services = connect_namespace(namespace)?;
            let en = services
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT * FROM BatteryStatus"),
                    WBEM_GENERIC_FLAG_TYPE(0),
                    None::<&IWbemContext>,
                )
                .map_err(|e| werr("ExecQuery BatteryStatus", &e))?;
            let mut objs = [None];
            let mut n = 0u32;
            let hr = en.Next(-1, &mut objs, &mut n);
            if hr.is_err() {
                bail!("Next thất bại (0x{:08X})", hr.0 as u32);
            }
            Ok(())
        })()
        .is_ok();

        CoUninitialize();
        ok
    }
}

/// Kiểm tra nhanh: máy có kênh ACPI-WMI của Acer và ta có quyền đọc không.
pub fn has_acer_wmi() -> bool {
    Backend::open(HwProfile::default()).is_ok()
}
