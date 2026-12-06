//! Coletor nativo de sensores de hardware (100% user-mode, sem drivers de terceiros):
//! - **AMD Radeon** via biblioteca oficial do driver (`atiadlxx.dll` / ADL2 PM Log — RX 5000/6000/7000/9000)
//! - **NVIDIA GeForce** via biblioteca oficial do driver (`nvml.dll` / NVML)
//! - **RAM do sistema** via Win32 `GlobalMemoryStatusEx`
//!
//! Funciona mesmo sem MSI Afterburner ou RTSS abertos.

use std::ffi::{c_char, c_void, OsStr};
use std::os::windows::ffi::OsStrExt;

#[derive(Debug, Clone, Copy, Default)]
pub struct HwSample {
    pub gpu_temp_c: Option<f64>,
    pub gpu_clock_mhz: Option<u32>,
    pub gpu_power_w: Option<f64>,
    pub gpu_fan_pct: Option<u32>,
    pub gpu_load_pct: Option<f64>,
    pub cpu_temp_c: Option<f64>,
    pub cpu_clock_mhz: Option<u32>,
    pub cpu_power_w: Option<f64>,
    pub ram_used_gb: Option<f64>,
    pub ram_total_gb: Option<f64>,
}

// ---------- Win32 kernel32 FFI ----------

#[repr(C)]
struct MemoryStatusEx {
    dw_length: u32,
    dw_memory_load: u32,
    ull_total_phys: u64,
    ull_avail_phys: u64,
    ull_total_page_file: u64,
    ull_avail_page_file: u64,
    ull_total_virtual: u64,
    ull_avail_virtual: u64,
    ull_avail_extended_virtual: u64,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
    fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const c_char) -> *mut c_void;
    fn FreeLibrary(h_lib_module: *mut c_void) -> i32;
    fn LocalAlloc(u_flags: u32, u_bytes: usize) -> *mut c_void;
    fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
}

fn wide_z(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

unsafe fn proc_addr<T>(hmod: *mut c_void, name: &[u8]) -> Option<T> {
    let p = unsafe { GetProcAddress(hmod, name.as_ptr() as *const c_char) };
    if p.is_null() {
        None
    } else {
        Some(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&p) })
    }
}

/// Lê RAM usada e total em GB via `GlobalMemoryStatusEx` (instantâneo, zero overhead).
pub fn read_ram_gb() -> (Option<f64>, Option<f64>) {
    let mut ms = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    if unsafe { GlobalMemoryStatusEx(&mut ms) } == 0 || ms.ull_total_phys == 0 {
        return (None, None);
    }
    const GIB: f64 = 1_073_741_824.0;
    let total = ms.ull_total_phys as f64 / GIB;
    let used = ms.ull_total_phys.saturating_sub(ms.ull_avail_phys) as f64 / GIB;
    (Some((used * 10.0).round() / 10.0), Some((total * 10.0).round() / 10.0))
}

// ---------- AMD ADL2 (`atiadlxx.dll`) ----------

const ADL_OK: i32 = 0;
const ADL_MAX_PATH: usize = 256;
const ADL_PMLOG_MAX_SENSORS: usize = 256;

const PMLOG_CLK_GFXCLK: usize = 1;
const PMLOG_TEMPERATURE_EDGE: usize = 8;
const PMLOG_FAN_PERCENTAGE: usize = 15;
const PMLOG_INFO_ACTIVITY_GFX: usize = 19;
const PMLOG_ASIC_POWER: usize = 23;
const PMLOG_TEMPERATURE_HOTSPOT: usize = 27;
const PMLOG_TEMPERATURE_GFX: usize = 28;
const PMLOG_GFX_POWER: usize = 30;
const PMLOG_TEMPERATURE_CPU: usize = 32;
const PMLOG_CPU_POWER: usize = 33;
const PMLOG_CLK_CPUCLK: usize = 34;
const PMLOG_BOARD_POWER: usize = 73;

#[repr(C)]
#[derive(Clone, Copy)]
struct AdlAdapterInfo {
    i_size: i32,
    i_adapter_index: i32,
    str_udid: [u8; ADL_MAX_PATH],
    i_bus_number: i32,
    i_device_number: i32,
    i_function_number: i32,
    i_vendor_id: i32,
    str_adapter_name: [u8; ADL_MAX_PATH],
    str_display_name: [u8; ADL_MAX_PATH],
    i_present: i32,
    i_exist: i32,
    str_driver_path: [u8; ADL_MAX_PATH],
    str_driver_path_ext: [u8; ADL_MAX_PATH],
    str_pnp_string: [u8; ADL_MAX_PATH],
    i_os_display_index: i32,
}

impl AdlAdapterInfo {
    fn zeroed() -> Self {
        Self {
            i_size: std::mem::size_of::<Self>() as i32,
            i_adapter_index: 0,
            str_udid: [0; ADL_MAX_PATH],
            i_bus_number: 0,
            i_device_number: 0,
            i_function_number: 0,
            i_vendor_id: 0,
            str_adapter_name: [0; ADL_MAX_PATH],
            str_display_name: [0; ADL_MAX_PATH],
            i_present: 0,
            i_exist: 0,
            str_driver_path: [0; ADL_MAX_PATH],
            str_driver_path_ext: [0; ADL_MAX_PATH],
            str_pnp_string: [0; ADL_MAX_PATH],
            i_os_display_index: 0,
        }
    }

    fn name(&self) -> String {
        let end = self
            .str_adapter_name
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.str_adapter_name.len());
        String::from_utf8_lossy(&self.str_adapter_name[..end]).trim().to_string()
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AdlSingleSensorData {
    supported: i32,
    value: i32,
}

#[repr(C)]
struct AdlPmLogDataOutput {
    size: i32,
    sensors: [AdlSingleSensorData; ADL_PMLOG_MAX_SENSORS],
}

impl AdlPmLogDataOutput {
    fn zeroed() -> Self {
        Self {
            size: std::mem::size_of::<Self>() as i32,
            sensors: [AdlSingleSensorData { supported: 0, value: 0 }; ADL_PMLOG_MAX_SENSORS],
        }
    }

    fn get(&self, idx: usize) -> Option<i32> {
        let s = self.sensors.get(idx)?;
        (s.supported != 0).then_some(s.value)
    }
}

type AdlMallocFn = unsafe extern "system" fn(i32) -> *mut c_void;
type Adl2MainControlCreateFn = unsafe extern "system" fn(AdlMallocFn, i32, *mut *mut c_void) -> i32;
type Adl2MainControlDestroyFn = unsafe extern "system" fn(*mut c_void) -> i32;
type Adl2AdapterNumFn = unsafe extern "system" fn(*mut c_void, *mut i32) -> i32;
type Adl2AdapterInfoFn = unsafe extern "system" fn(*mut c_void, *mut AdlAdapterInfo, i32) -> i32;
type Adl2QueryPmLogFn = unsafe extern "system" fn(*mut c_void, i32, *mut AdlPmLogDataOutput) -> i32;

unsafe extern "system" fn adl_malloc(size: i32) -> *mut c_void {
    if size <= 0 {
        std::ptr::null_mut()
    } else {
        unsafe { LocalAlloc(0, size as usize) }
    }
}

struct AmdAdlProvider {
    hmod: *mut c_void,
    ctx: *mut c_void,
    adapter_idx: i32,
    adapter_name: String,
    destroy_fn: Adl2MainControlDestroyFn,
    query_pm_fn: Adl2QueryPmLogFn,
}

unsafe impl Send for AmdAdlProvider {}

impl AmdAdlProvider {
    fn open() -> Option<Self> {
        unsafe {
            let lib = wide_z("atiadlxx.dll");
            let hmod = LoadLibraryW(lib.as_ptr());
            if hmod.is_null() {
                return None;
            }

            let create_fn: Adl2MainControlCreateFn = match proc_addr(hmod, b"ADL2_Main_Control_Create\0") {
                Some(f) => f,
                None => {
                    let _ = FreeLibrary(hmod);
                    return None;
                }
            };
            let destroy_fn: Adl2MainControlDestroyFn = match proc_addr(hmod, b"ADL2_Main_Control_Destroy\0") {
                Some(f) => f,
                None => {
                    let _ = FreeLibrary(hmod);
                    return None;
                }
            };
            let num_fn: Adl2AdapterNumFn = match proc_addr(hmod, b"ADL2_Adapter_NumberOfAdapters_Get\0") {
                Some(f) => f,
                None => {
                    let _ = FreeLibrary(hmod);
                    return None;
                }
            };
            let info_fn: Adl2AdapterInfoFn = match proc_addr(hmod, b"ADL2_Adapter_AdapterInfo_Get\0") {
                Some(f) => f,
                None => {
                    let _ = FreeLibrary(hmod);
                    return None;
                }
            };
            let query_pm_fn: Adl2QueryPmLogFn = match proc_addr(hmod, b"ADL2_New_QueryPMLogData_Get\0") {
                Some(f) => f,
                None => {
                    let _ = FreeLibrary(hmod);
                    return None;
                }
            };

            let mut ctx: *mut c_void = std::ptr::null_mut();
            if create_fn(adl_malloc, 1, &mut ctx) != ADL_OK || ctx.is_null() {
                let _ = FreeLibrary(hmod);
                return None;
            }

            let mut num_adapters: i32 = 0;
            if num_fn(ctx, &mut num_adapters) != ADL_OK || num_adapters <= 0 || num_adapters > 128 {
                let _ = destroy_fn(ctx);
                let _ = FreeLibrary(hmod);
                return None;
            }

            let mut infos = vec![AdlAdapterInfo::zeroed(); num_adapters as usize];
            let total_bytes = (infos.len() * std::mem::size_of::<AdlAdapterInfo>()) as i32;
            if info_fn(ctx, infos.as_mut_ptr(), total_bytes) != ADL_OK {
                let _ = destroy_fn(ctx);
                let _ = FreeLibrary(hmod);
                return None;
            }

            // Escolhe a melhor GPU AMD física (prioriza dGPU sobre iGPU Ryzen quando ambas existem)
            let mut seen_bdf = Vec::<(i32, i32)>::new();
            let mut best: Option<(i32, i32, String)> = None; // (score, adapter_idx, name)
            for a in &infos {
                // AMD vendor ID no ADL pode vir como 1002 (decimal) ou 0x1002
                if a.i_vendor_id != 1002 && a.i_vendor_id != 0x1002 {
                    continue;
                }
                let bdf = (a.i_bus_number, a.i_device_number);
                if seen_bdf.contains(&bdf) {
                    continue;
                }
                seen_bdf.push(bdf);

                let mut out = AdlPmLogDataOutput::zeroed();
                if query_pm_fn(ctx, a.i_adapter_index, &mut out) != ADL_OK {
                    continue;
                }
                let has_temp = out.get(PMLOG_TEMPERATURE_EDGE).is_some()
                    || out.get(PMLOG_TEMPERATURE_HOTSPOT).is_some()
                    || out.get(PMLOG_TEMPERATURE_GFX).is_some();
                let has_clk = out.get(PMLOG_CLK_GFXCLK).is_some();
                let has_pwr = out.get(PMLOG_BOARD_POWER).is_some()
                    || out.get(PMLOG_ASIC_POWER).is_some()
                    || out.get(PMLOG_GFX_POWER).is_some();
                if !has_temp && !has_clk && !has_pwr {
                    continue;
                }
                let name = a.name();
                let low = name.to_ascii_lowercase();
                let looks_igpu = low == "amd radeon(tm) graphics" || low == "amd radeon graphics";
                let mut score: i32 = 0;
                if !looks_igpu {
                    score += 50;
                }
                if a.i_present != 0 {
                    score += 10;
                }
                if has_temp {
                    score += 15;
                }
                if has_pwr {
                    score += 15;
                }
                if has_clk {
                    score += 10;
                }
                if out.get(PMLOG_FAN_PERCENTAGE).is_some() {
                    score += 10;
                }
                if best.as_ref().is_none_or(|b| score > b.0) {
                    best = Some((score, a.i_adapter_index, name));
                }
            }

            let Some((_, adapter_idx, adapter_name)) = best else {
                let _ = destroy_fn(ctx);
                let _ = FreeLibrary(hmod);
                return None;
            };

            Some(Self {
                hmod,
                ctx,
                adapter_idx,
                adapter_name,
                destroy_fn,
                query_pm_fn,
            })
        }
    }

    fn sample(&self, out_sample: &mut HwSample) {
        let mut out = AdlPmLogDataOutput::zeroed();
        let rc = unsafe { (self.query_pm_fn)(self.ctx, self.adapter_idx, &mut out) };
        if rc != ADL_OK {
            return;
        }
        let temp = out
            .get(PMLOG_TEMPERATURE_EDGE)
            .filter(|&v| (1..=130).contains(&v))
            .or_else(|| out.get(PMLOG_TEMPERATURE_GFX).filter(|&v| (1..=130).contains(&v)))
            .or_else(|| out.get(PMLOG_TEMPERATURE_HOTSPOT).filter(|&v| (1..=130).contains(&v)));
        if let Some(t) = temp {
            out_sample.gpu_temp_c = Some(t as f64);
        }
        if let Some(clk) = out.get(PMLOG_CLK_GFXCLK).filter(|&v| (10..=5500).contains(&v)) {
            out_sample.gpu_clock_mhz = Some(clk as u32);
        }
        let power = out
            .get(PMLOG_BOARD_POWER)
            .filter(|&v| (1..=1000).contains(&v))
            .or_else(|| out.get(PMLOG_ASIC_POWER).filter(|&v| (1..=1000).contains(&v)))
            .or_else(|| out.get(PMLOG_GFX_POWER).filter(|&v| (1..=1000).contains(&v)));
        if let Some(w) = power {
            out_sample.gpu_power_w = Some(w as f64);
        }
        if let Some(fan) = out.get(PMLOG_FAN_PERCENTAGE).filter(|&v| (0..=100).contains(&v)) {
            out_sample.gpu_fan_pct = Some(fan as u32);
        }
        if let Some(load) = out.get(PMLOG_INFO_ACTIVITY_GFX).filter(|&v| (0..=100).contains(&v)) {
            out_sample.gpu_load_pct = Some(load as f64);
        }
        if let Some(ct) = out.get(PMLOG_TEMPERATURE_CPU).filter(|&v| (1..=125).contains(&v)) {
            out_sample.cpu_temp_c = Some(ct as f64);
        }
        if let Some(cw) = out.get(PMLOG_CPU_POWER).filter(|&v| (1..=500).contains(&v)) {
            out_sample.cpu_power_w = Some(cw as f64);
        }
        if let Some(cc) = out.get(PMLOG_CLK_CPUCLK).filter(|&v| (200..=9000).contains(&v)) {
            out_sample.cpu_clock_mhz = Some(cc as u32);
        }
    }
}

impl Drop for AmdAdlProvider {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.destroy_fn)(self.ctx);
            let _ = FreeLibrary(self.hmod);
        }
    }
}

// ---------- NVIDIA NVML (`nvml.dll`) ----------

#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

type NvmlInitFn = unsafe extern "system" fn() -> u32;
type NvmlShutdownFn = unsafe extern "system" fn() -> u32;
type NvmlDeviceCountFn = unsafe extern "system" fn(*mut u32) -> u32;
type NvmlDeviceHandleFn = unsafe extern "system" fn(u32, *mut *mut c_void) -> u32;
type NvmlGetTempFn = unsafe extern "system" fn(*mut c_void, u32, *mut u32) -> u32;
type NvmlGetClockFn = unsafe extern "system" fn(*mut c_void, u32, *mut u32) -> u32;
type NvmlGetPowerFn = unsafe extern "system" fn(*mut c_void, *mut u32) -> u32;
type NvmlGetFanFn = unsafe extern "system" fn(*mut c_void, *mut u32) -> u32;
type NvmlGetUtilFn = unsafe extern "system" fn(*mut c_void, *mut NvmlUtilization) -> u32;

struct NvidiaNvmlProvider {
    hmod: *mut c_void,
    dev: *mut c_void,
    shutdown_fn: NvmlShutdownFn,
    temp_fn: Option<NvmlGetTempFn>,
    clock_fn: Option<NvmlGetClockFn>,
    power_fn: Option<NvmlGetPowerFn>,
    fan_fn: Option<NvmlGetFanFn>,
    util_fn: Option<NvmlGetUtilFn>,
}

unsafe impl Send for NvidiaNvmlProvider {}

impl NvidiaNvmlProvider {
    fn open() -> Option<Self> {
        unsafe {
            let lib = wide_z("nvml.dll");
            let hmod = LoadLibraryW(lib.as_ptr());
            if hmod.is_null() {
                return None;
            }
            let init_fn: NvmlInitFn = match proc_addr(hmod, b"nvmlInit_v2\0") {
                Some(f) => f,
                None => {
                    let _ = FreeLibrary(hmod);
                    return None;
                }
            };
            let shutdown_fn: NvmlShutdownFn = match proc_addr(hmod, b"nvmlShutdown\0") {
                Some(f) => f,
                None => {
                    let _ = FreeLibrary(hmod);
                    return None;
                }
            };
            let count_fn: NvmlDeviceCountFn = match proc_addr(hmod, b"nvmlDeviceGetCount_v2\0") {
                Some(f) => f,
                None => {
                    let _ = FreeLibrary(hmod);
                    return None;
                }
            };
            let handle_fn: NvmlDeviceHandleFn = match proc_addr(hmod, b"nvmlDeviceGetHandleByIndex_v2\0") {
                Some(f) => f,
                None => {
                    let _ = FreeLibrary(hmod);
                    return None;
                }
            };
            if init_fn() != 0 {
                let _ = FreeLibrary(hmod);
                return None;
            }
            let mut count: u32 = 0;
            let mut dev: *mut c_void = std::ptr::null_mut();
            if count_fn(&mut count) != 0 || count == 0 || handle_fn(0, &mut dev) != 0 || dev.is_null() {
                let _ = shutdown_fn();
                let _ = FreeLibrary(hmod);
                return None;
            }
            Some(Self {
                hmod,
                dev,
                shutdown_fn,
                temp_fn: proc_addr(hmod, b"nvmlDeviceGetTemperature\0"),
                clock_fn: proc_addr(hmod, b"nvmlDeviceGetClockInfo\0"),
                power_fn: proc_addr(hmod, b"nvmlDeviceGetPowerUsage\0"),
                fan_fn: proc_addr(hmod, b"nvmlDeviceGetFanSpeed\0"),
                util_fn: proc_addr(hmod, b"nvmlDeviceGetUtilizationRates\0"),
            })
        }
    }

    fn sample(&self, out: &mut HwSample) {
        unsafe {
            if let Some(f) = self.temp_fn {
                let mut t: u32 = 0;
                if f(self.dev, 0, &mut t) == 0 && (1..=130).contains(&t) {
                    out.gpu_temp_c = Some(t as f64);
                }
            }
            if let Some(f) = self.clock_fn {
                let mut mhz: u32 = 0;
                if f(self.dev, 0, &mut mhz) == 0 && (10..=5500).contains(&mhz) {
                    out.gpu_clock_mhz = Some(mhz);
                }
            }
            if let Some(f) = self.power_fn {
                let mut mw: u32 = 0;
                if f(self.dev, &mut mw) == 0 && mw >= 1000 && mw <= 1_000_000 {
                    out.gpu_power_w = Some(((mw as f64 / 1000.0) * 10.0).round() / 10.0);
                }
            }
            if let Some(f) = self.fan_fn {
                let mut fan: u32 = 0;
                if f(self.dev, &mut fan) == 0 && fan <= 100 {
                    out.gpu_fan_pct = Some(fan);
                }
            }
            if let Some(f) = self.util_fn {
                let mut u = NvmlUtilization { gpu: 0, memory: 0 };
                if f(self.dev, &mut u) == 0 && u.gpu <= 100 {
                    out.gpu_load_pct = Some(u.gpu as f64);
                }
            }
        }
    }
}

impl Drop for NvidiaNvmlProvider {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.shutdown_fn)();
            let _ = FreeLibrary(self.hmod);
        }
    }
}

enum GpuVendorProvider {
    Amd(AmdAdlProvider),
    Nvidia(NvidiaNvmlProvider),
    None,
}

/// Coletor unificado de sensores nativos (GPU via ADL2/NVML + RAM via Win32).
pub struct NativeHwSensors {
    gpu: GpuVendorProvider,
}

impl NativeHwSensors {
    pub fn open() -> Self {
        if let Some(amd) = AmdAdlProvider::open() {
            crate::logger::info("SENSORS", format!("AMD ADL2 ativo: {}", amd.adapter_name));
            return Self { gpu: GpuVendorProvider::Amd(amd) };
        }
        if let Some(nv) = NvidiaNvmlProvider::open() {
            crate::logger::info("SENSORS", "NVIDIA NVML ativo");
            return Self { gpu: GpuVendorProvider::Nvidia(nv) };
        }
        Self { gpu: GpuVendorProvider::None }
    }

    pub fn sample(&self) -> HwSample {
        let mut s = HwSample::default();
        match &self.gpu {
            GpuVendorProvider::Amd(a) => a.sample(&mut s),
            GpuVendorProvider::Nvidia(n) => n.sample(&mut s),
            GpuVendorProvider::None => {}
        }
        let (ram_used, ram_total) = read_ram_gb();
        s.ram_used_gb = ram_used;
        s.ram_total_gb = ram_total;
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_and_adl_struct_sizes_match_abi() {
        assert_eq!(std::mem::size_of::<MemoryStatusEx>(), 64);
        assert_eq!(std::mem::size_of::<AdlAdapterInfo>(), 1572);
        assert_eq!(std::mem::size_of::<AdlSingleSensorData>(), 8);
        assert_eq!(std::mem::size_of::<AdlPmLogDataOutput>(), 4 + 256 * 8);
    }

    #[test]
    fn reads_real_ram_and_native_gpu_sensors() {
        let sensors = NativeHwSensors::open();
        let s = sensors.sample();
        println!("NativeHwSensors sample: {s:?}");
        assert!(s.ram_total_gb.unwrap_or(0.0) >= 4.0);
        assert!(s.ram_used_gb.unwrap_or(0.0) > 0.5);
        // Em PC com GPU AMD/NVIDIA real, esperamos ao menos temperatura ou clock nativo
        assert!(
            s.gpu_temp_c.is_some() || s.gpu_clock_mhz.is_some() || s.gpu_power_w.is_some(),
            "esperava ao menos 1 sensor nativo da GPU (temp/clock/watts), veio {s:?}"
        );
    }
}
