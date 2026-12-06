//! Integração oficial e documentada via Shared Memory (somente leitura de métricas + slot OSD opcional):
//! - **MSI Afterburner (`MAHMSharedMemory`)**: lê sensores reais (Temp GPU/CPU, Clock, Watts, Fan, VRAM, RAM)
//!   conforme `SDK\Include\MAHMSharedMemory.h`.
//! - **RivaTuner Statistics Server (`RTSSSharedMemoryV2`)**: lê FPS, Frametime, 1%/0.1% Low, API gráfica
//!   (`D3D12`/`D3D11`/`Vulkan`) e resolução do jogo em foco, além de espelhar opcionalmente o texto do
//!   VONRYX em um slot dedicado `"VONRYX"` para jogos em Tela Cheia Exclusiva (`SDK\Include\RTSSSharedMemory.h`).
//!
//! Zero injeção de DLL, zero drivers de kernel, 100% compatível com anti-cheat.

use serde::Serialize;
use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicU32, Ordering};

const FILE_MAP_READ: u32 = 0x0004;
const FILE_MAP_ALL_ACCESS: u32 = 0x000F_001F;
const PAGE_READONLY: u32 = 0x02;

const MAHM_SIG: u32 = 0x4D41_484D; // 'MAHM'
const RTSS_SIG: u32 = 0x5254_5353; // 'RTSS'
const MAX_PATH: usize = 260;

// Official MAHM MONITORING_SOURCE_ID_* constants
const SRC_GPU_TEMP: u32 = 0x0000_0000;
const SRC_FAN_SPEED: u32 = 0x0000_0010;
const SRC_CORE_CLOCK: u32 = 0x0000_0020;
const SRC_GPU_USAGE: u32 = 0x0000_0030;
const SRC_MEM_USAGE: u32 = 0x0000_0031;
const SRC_GPU_ABS_POWER: u32 = 0x0000_0061;
const SRC_CPU_TEMP: u32 = 0x0000_0080;
const SRC_CPU_USAGE: u32 = 0x0000_0090;
const SRC_RAM_USAGE: u32 = 0x0000_0091;
const SRC_CPU_CLOCK: u32 = 0x0000_00A0;
const SRC_CPU_POWER: u32 = 0x0000_0100;

const VONRYX_OSD_OWNER: &[u8] = b"VONRYX";

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenFileMappingW(dw_desired_access: u32, b_inherit_handle: i32, lp_name: *const u16) -> *mut c_void;
    fn MapViewOfFile(
        h_file_mapping_object: *mut c_void,
        dw_desired_access: u32,
        dw_file_offset_high: u32,
        dw_file_offset_low: u32,
        dw_number_of_bytes_to_map: usize,
    ) -> *mut c_void;
    fn UnmapViewOfFile(lp_base_address: *const c_void) -> i32;
    fn CloseHandle(h_object: *mut c_void) -> i32;
    fn VirtualQuery(lp_address: *const c_void, lp_buffer: *mut MemoryBasicInformation, dw_length: usize) -> usize;
    fn GetTickCount() -> u32;
}

#[repr(C)]
struct MemoryBasicInformation {
    base_address: *mut c_void,
    allocation_base: *mut c_void,
    allocation_protect: u32,
    partition_id: u16,
    _pad0: u16,
    region_size: usize,
    state: u32,
    protect: u32,
    type_: u32,
    _pad1: u32,
}

fn wide_z(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

struct MappedRegion {
    handle: *mut c_void,
    ptr: *mut u8,
    size: usize,
}

impl MappedRegion {
    fn open(name: &str, access: u32) -> Option<Self> {
        let w = wide_z(name);
        unsafe {
            let handle = OpenFileMappingW(access, 0, w.as_ptr());
            if handle.is_null() {
                return None;
            }
            let ptr = MapViewOfFile(handle, access, 0, 0, 0) as *mut u8;
            if ptr.is_null() {
                let _ = CloseHandle(handle);
                return None;
            }
            let mut mbi = std::mem::zeroed::<MemoryBasicInformation>();
            let q = VirtualQuery(
                ptr as *const c_void,
                &mut mbi,
                std::mem::size_of::<MemoryBasicInformation>(),
            );
            let size = if q != 0 { mbi.region_size } else { 0 };
            if size < 64 {
                let _ = UnmapViewOfFile(ptr as *const c_void);
                let _ = CloseHandle(handle);
                return None;
            }
            Some(Self { handle, ptr, size })
        }
    }
}

impl Drop for MappedRegion {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.ptr as *const c_void);
            let _ = CloseHandle(self.handle);
        }
    }
}

// ---------- MSI Afterburner (`MAHMSharedMemory`) ----------

#[repr(C)]
#[derive(Clone, Copy)]
struct MahmHeader {
    dw_signature: u32,
    dw_version: u32,
    dw_header_size: u32,
    dw_num_entries: u32,
    dw_entry_size: u32,
    time: i32,
    dw_num_gpu_entries: u32,
    dw_gpu_entry_size: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MahmEntry {
    sz_src_name: [u8; MAX_PATH],
    sz_src_units: [u8; MAX_PATH],
    sz_localized_src_name: [u8; MAX_PATH],
    sz_localized_src_units: [u8; MAX_PATH],
    sz_recommended_format: [u8; MAX_PATH],
    data: f32,
    min_limit: f32,
    max_limit: f32,
    dw_flags: u32,
    dw_gpu: u32,
    dw_src_id: u32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AfterburnerSample {
    pub gpu_temp_c: Option<f64>,
    pub gpu_clock_mhz: Option<u32>,
    pub gpu_power_w: Option<f64>,
    pub gpu_fan_pct: Option<u32>,
    pub gpu_load_pct: Option<f64>,
    pub vram_gb: Option<f64>,
    pub cpu_temp_c: Option<f64>,
    pub cpu_clock_mhz: Option<u32>,
    pub cpu_power_w: Option<f64>,
    pub cpu_load_pct: Option<f64>,
    pub ram_used_gb: Option<f64>,
}

fn cstr_prefix(buf: &[u8]) -> &str {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    std::str::from_utf8(&buf[..end]).unwrap_or("").trim()
}

pub fn read_afterburner() -> Option<AfterburnerSample> {
    let reg = MappedRegion::open("MAHMSharedMemory", FILE_MAP_READ)?;
    if reg.size < std::mem::size_of::<MahmHeader>() {
        return None;
    }
    let hdr = unsafe { std::ptr::read_unaligned(reg.ptr as *const MahmHeader) };
    if hdr.dw_signature != MAHM_SIG || hdr.dw_version < 0x0002_0000 {
        return None;
    }
    let hdr_sz = hdr.dw_header_size as usize;
    let entry_sz = hdr.dw_entry_size as usize;
    let count = (hdr.dw_num_entries as usize).min(512);
    if hdr_sz < std::mem::size_of::<MahmHeader>() || entry_sz < std::mem::size_of::<MahmEntry>() {
        return None;
    }

    let mut out = AfterburnerSample::default();
    for i in 0..count {
        let off = hdr_sz.checked_add(i.checked_mul(entry_sz)?)?;
        if off.checked_add(std::mem::size_of::<MahmEntry>())? > reg.size {
            break;
        }
        let e = unsafe { std::ptr::read_unaligned(reg.ptr.add(off) as *const MahmEntry) };
        if !e.data.is_finite() || e.data > 1e15 || e.data < 0.0 {
            continue;
        }
        // Usa GPU 0 ou fonte global (0xFFFFFFFF)
        if e.dw_gpu != 0 && e.dw_gpu != 0xFFFF_FFFF {
            continue;
        }
        let v = e.data as f64;
        match e.dw_src_id {
            SRC_GPU_TEMP if out.gpu_temp_c.is_none() && (1.0..=130.0).contains(&v) => {
                out.gpu_temp_c = Some(round1(v));
            }
            SRC_FAN_SPEED if out.gpu_fan_pct.is_none() && v <= 100.0 => {
                out.gpu_fan_pct = Some(v.round() as u32);
            }
            SRC_CORE_CLOCK if out.gpu_clock_mhz.is_none() && (10.0..=5500.0).contains(&v) => {
                out.gpu_clock_mhz = Some(v.round() as u32);
            }
            SRC_GPU_USAGE if out.gpu_load_pct.is_none() && v <= 100.0 => {
                out.gpu_load_pct = Some(round1(v));
            }
            SRC_MEM_USAGE if out.vram_gb.is_none() && v > 0.0 => {
                // MAHM informa VRAM em MB
                out.vram_gb = Some(round2(v / 1024.0));
            }
            SRC_GPU_ABS_POWER if out.gpu_power_w.is_none() && (1.0..=1000.0).contains(&v) => {
                out.gpu_power_w = Some(round1(v));
            }
            SRC_CPU_TEMP if out.cpu_temp_c.is_none() && (1.0..=125.0).contains(&v) => {
                // Prefere "CPU temperature" agregado (ignora núcleos individuais se já tiver ou se for "CPU1 ...")
                let name = cstr_prefix(&e.sz_src_name);
                if name.eq_ignore_ascii_case("CPU temperature") || out.cpu_temp_c.is_none() {
                    out.cpu_temp_c = Some(round1(v));
                }
            }
            SRC_CPU_USAGE if out.cpu_load_pct.is_none() && v <= 100.0 => {
                let name = cstr_prefix(&e.sz_src_name);
                if name.eq_ignore_ascii_case("CPU usage") {
                    out.cpu_load_pct = Some(round1(v));
                }
            }
            SRC_RAM_USAGE if out.ram_used_gb.is_none() && v > 0.0 => {
                out.ram_used_gb = Some(round1(v / 1024.0));
            }
            SRC_CPU_CLOCK if out.cpu_clock_mhz.is_none() && (200.0..=9000.0).contains(&v) => {
                let name = cstr_prefix(&e.sz_src_name);
                if name.eq_ignore_ascii_case("CPU clock") || out.cpu_clock_mhz.is_none() {
                    out.cpu_clock_mhz = Some(v.round() as u32);
                }
            }
            SRC_CPU_POWER if out.cpu_power_w.is_none() && (1.0..=500.0).contains(&v) => {
                out.cpu_power_w = Some(round1(v));
            }
            _ => {}
        }
    }
    Some(out)
}

// ---------- RTSS (`RTSSSharedMemoryV2`) ----------

#[repr(C)]
#[derive(Clone, Copy)]
struct RtssHeader {
    dw_signature: u32,
    dw_version: u32,
    dw_app_entry_size: u32,
    dw_app_arr_offset: u32,
    dw_app_arr_size: u32,
    dw_osd_entry_size: u32,
    dw_osd_arr_offset: u32,
    dw_osd_arr_size: u32,
    dw_osd_frame: u32,
}

/// Prefixo exato de `RTSS_SHARED_MEMORY_APP_ENTRY` até `dwResolutionY` (v2.20),
/// verificado campo a campo contra `SDK\Include\RTSSSharedMemory.h`.
#[repr(C)]
#[derive(Clone, Copy)]
struct RtssAppEntryPrefix {
    dw_process_id: u32,
    sz_name: [u8; MAX_PATH],
    dw_flags: u32,
    dw_time0: u32,
    dw_time1: u32,
    dw_frames: u32,
    dw_frame_time: u32,
    dw_stat_flags: u32,
    dw_stat_time0: u32,
    dw_stat_time1: u32,
    dw_stat_frames: u32,
    dw_stat_count: u32,
    dw_stat_framerate_min: u32,
    dw_stat_framerate_avg: u32,
    dw_stat_framerate_max: u32,
    dw_osd_x: u32,
    dw_osd_y: u32,
    dw_osd_pixel: u32,
    dw_osd_color: u32,
    dw_osd_frame: u32,
    dw_screen_capture_flags: u32,
    sz_screen_capture_path: [u8; MAX_PATH],
    dw_osd_bgnd_color: u32,
    dw_video_capture_flags: u32,
    sz_video_capture_path: [u8; MAX_PATH],
    dw_video_framerate: u32,
    dw_video_framesize: u32,
    dw_video_format: u32,
    dw_video_quality: u32,
    dw_video_capture_threads: u32,
    dw_screen_capture_quality: u32,
    dw_screen_capture_threads: u32,
    dw_audio_capture_flags: u32,
    dw_video_capture_flags_ex: u32,
    dw_audio_capture_flags2: u32,
    dw_stat_frame_time_min: u32,
    dw_stat_frame_time_avg: u32,
    dw_stat_frame_time_max: u32,
    dw_stat_frame_time_count: u32,
    dw_stat_frame_time_buf: [u32; 1024],
    dw_stat_frame_time_buf_pos: u32,
    dw_stat_frame_time_buf_framerate: u32,
    qw_audio_capture_ptt_event_push: i64,
    qw_audio_capture_ptt_event_release: i64,
    qw_audio_capture_ptt_event_push2: i64,
    qw_audio_capture_ptt_event_release2: i64,
    dw_prerecord_size_limit: u32,
    dw_prerecord_time_limit: u32,
    qw_stat_total_time: i64,
    dw_stat_frame_time_low_buf: [u32; 1024],
    dw_stat_framerate_1_0_low: u32,
    dw_stat_framerate_0_1_low: u32,
    dw_1_0_low_buf_pos: u32,
    dw_0_1_low_buf_pos: u32,
    dw_process_perf_counters_flags: u32,
    dw_process_perf_counters_count: u32,
    dw_process_perf_counters_sampling_period: u32,
    dw_process_perf_counters_sampling_time: u32,
    dw_process_perf_counters_timestamp: u32,
    qw_latency_marker_present_timestamp: i64,
    dw_resolution_x: u32,
    dw_resolution_y: u32,
}

#[derive(Debug, Clone, Default)]
pub struct RtssAppSample {
    pub fps: f64,
    pub frametime_ms: f64,
    pub low1_fps: Option<f64>,
    pub low01_fps: Option<f64>,
    pub graphics_api: Option<String>,
    pub resolution: Option<String>,
}

fn decode_rtss_api(dw_version: u32, dw_flags: u32) -> Option<String> {
    if dw_version >= 0x0002_000A {
        match dw_flags & 0xFFFF {
            1 => Some("OpenGL".into()),
            2 => Some("DDraw".into()),
            3 => Some("D3D8".into()),
            4 | 5 => Some("D3D9".into()),
            6 => Some("D3D10".into()),
            7 => Some("D3D11".into()),
            8 | 9 => Some("D3D12".into()),
            10 => Some("Vulkan".into()),
            _ => None,
        }
    } else {
        if (dw_flags & 0x0100_0000) != 0 {
            Some("D3D11".into())
        } else if (dw_flags & 0x0010_0000) != 0 {
            Some("D3D10".into())
        } else if (dw_flags & 0x0001_0000) != 0 {
            Some("OpenGL".into())
        } else if (dw_flags & 0x0000_3000) != 0 {
            Some("D3D9".into())
        } else {
            None
        }
    }
}

/// Lê telemetria ao vivo do RTSS para `target_pid` (se RTSS estiver rodando e monitorando o processo).
pub fn read_rtss_app(target_pid: u32) -> Option<RtssAppSample> {
    if target_pid == 0 {
        return None;
    }
    let reg = MappedRegion::open("RTSSSharedMemoryV2", FILE_MAP_READ)?;
    if reg.size < std::mem::size_of::<RtssHeader>() {
        return None;
    }
    let hdr = unsafe { std::ptr::read_unaligned(reg.ptr as *const RtssHeader) };
    if hdr.dw_signature != RTSS_SIG || hdr.dw_version < 0x0002_0000 {
        return None;
    }
    let arr_off = hdr.dw_app_arr_offset as usize;
    let entry_sz = hdr.dw_app_entry_size as usize;
    let arr_cnt = (hdr.dw_app_arr_size as usize).min(256);
    if entry_sz < 284 {
        return None;
    }

    let now_tick = unsafe { GetTickCount() };
    for i in 0..arr_cnt {
        let off = arr_off.checked_add(i.checked_mul(entry_sz)?)?;
        if off.checked_add(284)? > reg.size {
            break;
        }
        let pid = unsafe { std::ptr::read_unaligned(reg.ptr.add(off) as *const u32) };
        if pid != target_pid {
            continue;
        }

        // Lê campos básicos presentes em qualquer v2.x
        let dw_flags = unsafe { std::ptr::read_unaligned(reg.ptr.add(off + 264) as *const u32) };
        let dw_time0 = unsafe { std::ptr::read_unaligned(reg.ptr.add(off + 268) as *const u32) };
        let dw_time1 = unsafe { std::ptr::read_unaligned(reg.ptr.add(off + 272) as *const u32) };
        let dw_frames = unsafe { std::ptr::read_unaligned(reg.ptr.add(off + 276) as *const u32) };
        let dw_frame_time = unsafe { std::ptr::read_unaligned(reg.ptr.add(off + 280) as *const u32) };

        // Verifica se a entrada está viva (atualizada nos últimos 4 segundos)
        let age_ms = now_tick.wrapping_sub(dw_time1);
        let stale = dw_time1 == 0 || age_ms > 4000;

        let dt = dw_time1.wrapping_sub(dw_time0);
        let fps = if !stale && dt > 0 && dt < 10_000 && dw_frames > 0 {
            1000.0 * (dw_frames as f64) / (dt as f64)
        } else if !stale && dw_frame_time > 0 && dw_frame_time < 5_000_000 {
            1_000_000.0 / (dw_frame_time as f64)
        } else {
            0.0
        };
        let frametime_ms = if !stale && dw_frame_time > 0 && dw_frame_time < 5_000_000 {
            dw_frame_time as f64 / 1000.0
        } else if fps > 0.0 {
            1000.0 / fps
        } else {
            0.0
        };

        let mut low1_fps = None;
        let mut low01_fps = None;
        let mut resolution = None;
        if entry_sz >= std::mem::size_of::<RtssAppEntryPrefix>()
            && off + std::mem::size_of::<RtssAppEntryPrefix>() <= reg.size
        {
            let full = unsafe { std::ptr::read_unaligned(reg.ptr.add(off) as *const RtssAppEntryPrefix) };
            if hdr.dw_version >= 0x0002_000D {
                if full.dw_stat_framerate_1_0_low > 0 && full.dw_stat_framerate_1_0_low < 20_000 {
                    low1_fps = Some(round1(full.dw_stat_framerate_1_0_low as f64 / 10.0));
                }
                if full.dw_stat_framerate_0_1_low > 0 && full.dw_stat_framerate_0_1_low < 20_000 {
                    low01_fps = Some(round1(full.dw_stat_framerate_0_1_low as f64 / 10.0));
                }
            }
            if hdr.dw_version >= 0x0002_0014
                && (320..=16384).contains(&full.dw_resolution_x)
                && (240..=16384).contains(&full.dw_resolution_y)
            {
                resolution = Some(format!("{}×{}", full.dw_resolution_x, full.dw_resolution_y));
            }
        }

        return Some(RtssAppSample {
            fps: round1(fps),
            frametime_ms: round1(frametime_ms),
            low1_fps,
            low01_fps,
            graphics_api: decode_rtss_api(hdr.dw_version, dw_flags),
            resolution,
        });
    }
    None
}

// ---------- RTSS OSD Slot Bridge (opcional para Tela Cheia Exclusiva) ----------

/// Escreve texto formatado do VONRYX no slot próprio `"VONRYX"` do `RTSSSharedMemoryV2`.
/// Não interfere no slot do MSI Afterburner nem de outros clientes.
#[allow(dead_code)]
pub fn write_rtss_osd(text: &str) -> bool {
    let Some(reg) = MappedRegion::open("RTSSSharedMemoryV2", FILE_MAP_ALL_ACCESS) else {
        return false;
    };
    if reg.size < std::mem::size_of::<RtssHeader>() {
        return false;
    }
    let hdr = unsafe { std::ptr::read_unaligned(reg.ptr as *const RtssHeader) };
    if hdr.dw_signature != RTSS_SIG || hdr.dw_version < 0x0002_0000 {
        return false;
    }
    let arr_off = hdr.dw_osd_arr_offset as usize;
    let entry_sz = hdr.dw_osd_entry_size as usize;
    let arr_cnt = (hdr.dw_osd_arr_size as usize).min(16);
    if entry_sz < 512 || arr_cnt == 0 {
        return false;
    }

    // Procura primeiro o slot já pertencente ao VONRYX; se não existir, pega um slot livre (preferindo índice >= 1)
    let mut target_slot: Option<usize> = None;
    let mut first_empty: Option<usize> = None;
    let mut empty_slot_zero = false;
    for i in 0..arr_cnt {
        let Some(off) = arr_off.checked_add(i * entry_sz) else {
            break;
        };
        if off + 512 > reg.size {
            break;
        }
        let owner_slice = unsafe { std::slice::from_raw_parts(reg.ptr.add(off + 256), 256) };
        let owner = cstr_prefix(owner_slice);
        if owner == "VONRYX" {
            target_slot = Some(i);
            break;
        }
        if owner.is_empty() {
            if i == 0 {
                empty_slot_zero = true;
            } else if first_empty.is_none() {
                first_empty = Some(i);
            }
        }
    }
    let slot = match target_slot.or(first_empty).or_else(|| empty_slot_zero.then_some(0)) {
        Some(s) => s,
        None => return false,
    };

    let off = arr_off + slot * entry_sz;
    unsafe {
        // Marca owner = "VONRYX"
        let owner_ptr = reg.ptr.add(off + 256);
        std::ptr::write_bytes(owner_ptr, 0, 256);
        std::ptr::copy_nonoverlapping(VONRYX_OSD_OWNER.as_ptr(), owner_ptr, VONRYX_OSD_OWNER.len());

        let bytes = text.as_bytes();
        // v2.7+ possui szOSDEx (4096 bytes) no offset +512
        if hdr.dw_version >= 0x0002_0007 && entry_sz >= 512 + 4096 && off + 512 + 4096 <= reg.size {
            std::ptr::write_bytes(reg.ptr.add(off), 0, 256);
            let ex_ptr = reg.ptr.add(off + 512);
            std::ptr::write_bytes(ex_ptr, 0, 4096);
            let n = bytes.len().min(4095);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ex_ptr, n);
        } else {
            let osd_ptr = reg.ptr.add(off);
            std::ptr::write_bytes(osd_ptr, 0, 256);
            let n = bytes.len().min(255);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), osd_ptr, n);
        }

        // Incrementa dwOSDFrame (offset 0x20) para o RTSS redesenhar na hora
        let frame_ptr = reg.ptr.add(0x20) as *const AtomicU32;
        (*frame_ptr).fetch_add(1, Ordering::AcqRel);
    }
    true
}

/// Libera o slot `"VONRYX"` no RTSS ao esconder/desativar o overlay ou fechar o app.
pub fn clear_rtss_osd() {
    let Some(reg) = MappedRegion::open("RTSSSharedMemoryV2", FILE_MAP_ALL_ACCESS) else {
        return;
    };
    if reg.size < std::mem::size_of::<RtssHeader>() {
        return;
    }
    let hdr = unsafe { std::ptr::read_unaligned(reg.ptr as *const RtssHeader) };
    if hdr.dw_signature != RTSS_SIG || hdr.dw_version < 0x0002_0000 {
        return;
    }
    let arr_off = hdr.dw_osd_arr_offset as usize;
    let entry_sz = hdr.dw_osd_entry_size as usize;
    let arr_cnt = (hdr.dw_osd_arr_size as usize).min(16);
    if entry_sz < 512 {
        return;
    }

    let mut cleared = false;
    for i in 0..arr_cnt {
        let Some(off) = arr_off.checked_add(i * entry_sz) else {
            break;
        };
        if off + 512 > reg.size {
            break;
        }
        let owner_slice = unsafe { std::slice::from_raw_parts(reg.ptr.add(off + 256), 256) };
        if cstr_prefix(owner_slice) == "VONRYX" {
            unsafe {
                std::ptr::write_bytes(reg.ptr.add(off), 0, 512);
                if hdr.dw_version >= 0x0002_0007 && entry_sz >= 512 + 4096 && off + 512 + 4096 <= reg.size {
                    std::ptr::write_bytes(reg.ptr.add(off + 512), 0, 4096);
                }
            }
            cleared = true;
        }
    }
    if cleared {
        unsafe {
            let frame_ptr = reg.ptr.add(0x20) as *const AtomicU32;
            (*frame_ptr).fetch_add(1, Ordering::AcqRel);
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CompanionStatus {
    pub afterburner_running: bool,
    pub rtss_running: bool,
    pub rtss_other_osd_active: bool,
}

pub fn companion_status() -> CompanionStatus {
    let afterburner_running = MappedRegion::open("MAHMSharedMemory", FILE_MAP_READ)
        .map(|r| {
            r.size >= 8
                && unsafe { std::ptr::read_unaligned(r.ptr as *const u32) } == MAHM_SIG
        })
        .unwrap_or(false);
    let (rtss_running, rtss_other_osd_active) =
        match MappedRegion::open("RTSSSharedMemoryV2", FILE_MAP_READ) {
            Some(r) if r.size >= std::mem::size_of::<RtssHeader>() => {
                let hdr = unsafe { std::ptr::read_unaligned(r.ptr as *const RtssHeader) };
                if hdr.dw_signature != RTSS_SIG || hdr.dw_version < 0x0002_0000 {
                    (false, false)
                } else {
                    let arr_off = hdr.dw_osd_arr_offset as usize;
                    let entry_sz = hdr.dw_osd_entry_size as usize;
                    let arr_cnt = (hdr.dw_osd_arr_size as usize).min(16);
                    let mut other = false;
                    if entry_sz >= 512 {
                        for i in 0..arr_cnt {
                            let Some(off) = arr_off.checked_add(i * entry_sz) else {
                                break;
                            };
                            if off + 512 > r.size {
                                break;
                            }
                            let owner_slice =
                                unsafe { std::slice::from_raw_parts(r.ptr.add(off + 256), 256) };
                            let owner = cstr_prefix(owner_slice);
                            if !owner.is_empty() && owner != "VONRYX" {
                                other = true;
                                break;
                            }
                        }
                    }
                    (true, other)
                }
            }
            _ => (false, false),
        };
    let _ = PAGE_READONLY;
    CompanionStatus {
        afterburner_running,
        rtss_running,
        rtss_other_osd_active,
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}
fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn shared_memory_struct_layouts_match_official_sdks() {
        assert_eq!(std::mem::size_of::<MahmHeader>(), 32);
        assert_eq!(std::mem::size_of::<MahmEntry>(), 1324);
        assert_eq!(offset_of!(MahmEntry, data), 1300);
        assert_eq!(offset_of!(MahmEntry, dw_gpu), 1316);
        assert_eq!(offset_of!(MahmEntry, dw_src_id), 1320);

        assert_eq!(std::mem::size_of::<RtssHeader>(), 36);
        assert_eq!(offset_of!(RtssAppEntryPrefix, dw_process_id), 0);
        assert_eq!(offset_of!(RtssAppEntryPrefix, dw_flags), 264);
        assert_eq!(offset_of!(RtssAppEntryPrefix, dw_time0), 268);
        assert_eq!(offset_of!(RtssAppEntryPrefix, dw_time1), 272);
        assert_eq!(offset_of!(RtssAppEntryPrefix, dw_frames), 276);
        assert_eq!(offset_of!(RtssAppEntryPrefix, dw_frame_time), 280);
    }

    #[test]
    fn decodes_rtss_api_flags_accurately() {
        assert_eq!(decode_rtss_api(0x0002_0014, 8).as_deref(), Some("D3D12"));
        assert_eq!(decode_rtss_api(0x0002_0014, 10).as_deref(), Some("Vulkan"));
        assert_eq!(decode_rtss_api(0x0002_0014, 7).as_deref(), Some("D3D11"));
        assert_eq!(decode_rtss_api(0x0002_0014, 1).as_deref(), Some("OpenGL"));
        assert_eq!(decode_rtss_api(0x0002_0014, 0), None);
    }
}
