//! Overlay transparente click-through (100% anti-cheat safe, sem injeção de DLL).
//!
//! - Criação lazy: a janela WebView2 `overlay` só é criada na primeira vez em que precisa aparecer.
//! - Só aparece automaticamente quando o jogo em captura está em primeiro plano (`GetForegroundWindow`),
//!   nunca por cima da janela do VONRYX ou da área de trabalho (salvo prévia manual ou atalho).
//! - Recebe frames em tempo real do pipe `--output_stdout` do PresentMon (via `capture::live_snapshot`),
//!   com fallback automático para PDH GPU/CPU/VRAM quando anti-cheat bloqueia frames.
//! - Atalhos globais nativos via Win32 `RegisterHotKey`:
//!   - `Alt + Shift + O` → Mostrar / esconder overlay (iniciando captura real no jogo em foco se ainda não estiver medindo)
//!   - `Alt + Shift + P` → Alternar entre os 5 estilos (01..05)

use crate::capture::{self, LiveSnapshot, LiveTracker};
use crate::games::Game;
use crate::logger;
use crate::shared_mem::{self, RtssAppSample};
use crate::store::{self, OverlayConfig};
use serde::Serialize;
use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

const MARGIN: f64 = 14.0;

/// Dimensões enxutas por estilo de overlay (evita superfície transparente gigante sobre jogos DX12/Vulkan).
fn style_window_size(style: &str, user_scale_pct: u8) -> (f64, f64) {
    let s = (user_scale_pct.clamp(80, 130) as f64) / 100.0;
    let (w, h) = match style {
        "01" => (430.0, 82.0),
        "02" => (356.0, 142.0),
        "03" => (256.0, 256.0),
        "04" => (410.0, 88.0),
        "05" => (410.0, 120.0),
        "06" => (316.0, 272.0),
        _ => (380.0, 180.0),
    };
    ((w * s).ceil(), (h * s).ceil())
}

const GWL_EXSTYLE: i32 = -20;
const WS_EX_TRANSPARENT: isize = 0x0000_0020;
const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
const WS_EX_TOPMOST: isize = 0x0000_0008;
const WS_EX_NOACTIVATE: isize = 0x0800_0000;

const SW_HIDE: i32 = 0;
const SW_SHOWNOACTIVATE: i32 = 4;
const HWND_TOPMOST: isize = -1;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_SHOWWINDOW: u32 = 0x0040;
const SWP_FRAMECHANGED: u32 = 0x0020;
const SWP_ASYNCWINDOWPOS: u32 = 0x4000;
const MONITOR_DEFAULTTONEAREST: u32 = 2;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

const MOD_ALT: u32 = 0x0001;
const MOD_SHIFT: u32 = 0x0004;
const MOD_NOREPEAT: u32 = 0x4000;
const VK_O: u32 = 0x4F;
const VK_P: u32 = 0x50;
const WM_HOTKEY: u32 = 0x0312;
const HK_TOGGLE: i32 = 1;
const HK_CYCLE: i32 = 2;

const FILE_SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
const STYLES: [&str; 6] = ["01", "02", "03", "04", "05", "06"];

const SHELL_EXES: &[&str] = &[
    "explorer.exe",
    "shellexperiencehost.exe",
    "searchhost.exe",
    "searchapp.exe",
    "startmenuexperiencehost.exe",
    "lockapp.exe",
    "applicationframehost.exe",
    "textinputhost.exe",
    "dwm.exe",
    "csrss.exe",
    "taskmgr.exe",
    "screenclippinghost.exe",
    "snippingtool.exe",
    "vonryx.exe",
];

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct MonitorInfo {
    cb_size: u32,
    rc_monitor: Rect,
    rc_work: Rect,
    dw_flags: u32,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Msg {
    hwnd: isize,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: Point,
}

#[repr(C)]
struct ChildPidSearch {
    host_pid: u32,
    found_pid: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: isize, index: i32, new_long: isize) -> isize;
    fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
    fn GetDpiForWindow(hwnd: isize) -> u32;
    fn MonitorFromWindow(hwnd: isize, flags: u32) -> isize;
    fn GetMonitorInfoW(hmonitor: isize, lpmi: *mut MonitorInfo) -> i32;
    fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetWindowTextW(hwnd: isize, lp_string: *mut u16, max_count: i32) -> i32;
    fn EnumChildWindows(
        hwnd_parent: isize,
        lp_enum_func: unsafe extern "system" fn(isize, isize) -> i32,
        lparam: isize,
    ) -> i32;
    fn RegisterHotKey(hwnd: isize, id: i32, modifiers: u32, vk: u32) -> i32;
    fn GetMessageW(msg: *mut Msg, hwnd: isize, min: u32, max: u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut std::ffi::c_void;
    fn QueryFullProcessImageNameW(
        process: *mut std::ffi::c_void,
        flags: u32,
        exe_name: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn CloseHandle(h_object: *mut std::ffi::c_void) -> i32;
}

unsafe extern "system" fn enum_uwp_child_proc(hwnd: isize, lparam: isize) -> i32 {
    let ctx = unsafe { &mut *(lparam as *mut ChildPidSearch) };
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid != 0 && pid != ctx.host_pid {
        ctx.found_pid = pid;
        return 0; // Encontrou o processo real do app UWP/Xbox
    }
    1
}

fn process_image_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        let _ = CloseHandle(h);
        if ok == 0 || len == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn exe_basename(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_string()
}

fn resolve_uwp_child_pid(parent_hwnd: isize, host_pid: u32) -> Option<u32> {
    let mut ctx = ChildPidSearch { host_pid, found_pid: 0 };
    unsafe {
        EnumChildWindows(parent_hwnd, enum_uwp_child_proc, (&mut ctx as *mut ChildPidSearch) as isize);
    }
    (ctx.found_pid != 0).then_some(ctx.found_pid)
}

fn window_title(hwnd: isize) -> String {
    let mut buf = vec![0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize]).trim().to_string()
}

/// Retorna o PID da janela em primeiro plano, resolvendo o processo filho real em apps UWP/Xbox (`ApplicationFrameHost.exe`).
fn foreground_pid_for_check(expected_pid: Option<u32>) -> u32 {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd == 0 {
            return 0;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || expected_pid == Some(pid) {
            return pid;
        }
        if let Some(path) = process_image_path(pid) {
            if exe_basename(&path).eq_ignore_ascii_case("applicationframehost.exe") {
                if let Some(child_pid) = resolve_uwp_child_pid(hwnd, pid) {
                    return child_pid;
                }
            }
        }
        pid
    }
}

#[derive(Debug, Clone)]
pub struct ForegroundTarget {
    pub pid: u32,
    pub exe_name: String,
    pub title: String,
}

fn resolve_foreground_target() -> Option<ForegroundTarget> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd == 0 {
        return None;
    }
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 {
        return None;
    }
    let mut exe_name = process_image_path(pid)
        .map(|p| exe_basename(&p))
        .unwrap_or_default();
    if exe_name.eq_ignore_ascii_case("applicationframehost.exe") {
        if let Some(child_pid) = resolve_uwp_child_pid(hwnd, pid) {
            pid = child_pid;
            exe_name = process_image_path(pid)
                .map(|p| exe_basename(&p))
                .unwrap_or_default();
        }
    }
    let title = window_title(hwnd);
    Some(ForegroundTarget { pid, exe_name, title })
}

fn is_ignorable_shell_or_self(pid: u32, exe_name: &str) -> bool {
    if pid == 0 || pid == std::process::id() {
        return true;
    }
    let low = exe_name.to_lowercase();
    SHELL_EXES.iter().any(|&s| s == low)
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct LiveTelemetry {
    pub active: bool,
    pub preview: bool,
    pub game_name: String,
    pub elapsed_s: u64,
    pub total_frames: usize,
    pub fps: f64,
    pub low1_fps: f64,
    pub low01_fps: f64,
    pub frametime_ms: f64,
    pub gpu_pct: Option<f64>,
    pub gpu_temp_c: Option<f64>,
    pub gpu_clock_mhz: Option<u32>,
    pub gpu_power_w: Option<f64>,
    pub gpu_fan_pct: Option<u32>,
    pub cpu_pct: Option<f64>,
    pub cpu_temp_c: Option<f64>,
    pub cpu_clock_mhz: Option<u32>,
    pub cpu_power_w: Option<f64>,
    pub vram_gb: Option<f64>,
    pub ram_used_gb: Option<f64>,
    pub ram_total_gb: Option<f64>,
    pub graphics_api: Option<String>,
    pub resolution: Option<String>,
    pub fps_source: String,
    pub refresh_hz: u32,
    pub bottleneck: String,
    pub stutters: usize,
    pub stutter_ms: Option<f64>,
    pub fallback_mode: bool,
    pub history_ms: Vec<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OverlayRuntime {
    pub config: OverlayConfig,
    pub theme: String,
    pub refresh_hz: u32,
    pub preview: bool,
    pub visible: bool,
}

#[derive(Default)]
struct Inner {
    preview: bool,
    hidden_by_hotkey: bool,
    forced_by_hotkey: bool,
    visible: bool,
    last_position: String,
    last_pid: Option<u32>,
    last_enabled: Option<bool>,
}

#[derive(Clone, Default)]
pub struct OverlayManager {
    inner: Arc<Mutex<Inner>>,
    /// Serializa criação, posicionamento e show/hide do HWND para evitar corrida entre hotkey e loop de telemetria
    win_lock: Arc<Mutex<()>>,
    hotkey_busy: Arc<AtomicBool>,
}

struct BusyGuard(Arc<AtomicBool>);
impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn build_telemetry_payload(
    s: LiveSnapshot,
    mut total_frames: usize,
    mut fps: f64,
    mut low1: f64,
    mut low01: f64,
    mut ft: f64,
    pm_gpu: Option<f64>,
    stutters: usize,
    stutter_ms: Option<f64>,
    mut history_ms: Vec<f64>,
    rtss: Option<&RtssAppSample>,
    rtss_history: Option<&[f64]>,
    runtime_override: Option<String>,
) -> LiveTelemetry {
    // Prioriza sempre o sensor nativo de hardware (AMD ADL2 / NVIDIA NVML / PDH) para uso real da GPU;
    // pm_gpu (GPUBusy / FrameTime) só entra como fallback se o sensor de hardware não responder.
    let gpu_pct = s.sys.and_then(|x| x.gpu_pct).map(round1).or(pm_gpu);
    let gpu_temp_c = s.sys.and_then(|x| x.gpu_temp_c).map(round1);
    let gpu_clock_mhz = s.sys.and_then(|x| x.gpu_clock_mhz);
    let gpu_power_w = s.sys.and_then(|x| x.gpu_power_w).map(round1);
    let gpu_fan_pct = s.sys.and_then(|x| x.gpu_fan_pct);
    let cpu_pct = s.sys.map(|x| round1(x.cpu_pct));
    let cpu_temp_c = s.sys.and_then(|x| x.cpu_temp_c).map(round1);
    let cpu_clock_mhz = s.sys.and_then(|x| x.cpu_clock_mhz);
    let cpu_power_w = s.sys.and_then(|x| x.cpu_power_w).map(round1);
    let vram_gb = s.sys.and_then(|x| x.vram_gb).map(round2);
    let ram_used_gb = s.sys.and_then(|x| x.ram_used_gb).map(round1);
    let ram_total_gb = s.sys.and_then(|x| x.ram_total_gb).map(round1);

    let mut fps_source = if fps > 0.0 { "PresentMon" } else { "Fallback" };
    // Se o PresentMon ainda não entregou frames (ex.: anti-cheat ou jogo aberto antes do VONRYX)
    // ou reportar anomalia severa frente ao hook real do RTSS, usa automaticamente o RTSSSharedMemoryV2.
    if let Some(r) = rtss {
        let pm_anomalous = fps > 0.0 && r.fps >= 30.0 && fps < r.fps * 0.45;
        if r.fps > 0.0 && (fps <= 0.0 || pm_anomalous) {
            fps = r.fps;
            ft = r.frametime_ms;
            if let Some(l1) = r.low1_fps {
                low1 = l1;
            }
            if let Some(l01) = r.low01_fps {
                low01 = l01;
            }
            total_frames = total_frames.max(1);
            if history_ms.is_empty() || pm_anomalous {
                if let Some(rh) = rtss_history {
                    history_ms = rh.to_vec();
                }
            }
            fps_source = "RTSS";
        }
    }

    let graphics_api = rtss
        .and_then(|r| r.graphics_api.clone())
        .or(runtime_override)
        .or(s.runtime);
    let resolution = rtss.and_then(|r| r.resolution.clone());

    let warmup_s = if s.streamed { 6 } else { 12 };
    let fallback_mode =
        fps <= 0.0 && (s.fallback_active || (total_frames == 0 && s.elapsed_s >= warmup_s));

    let bottleneck = match (gpu_pct, cpu_pct) {
        (Some(g), _) if g >= 85.0 => "GPU",
        (Some(g), Some(c)) if g < 65.0 && c >= 70.0 => "CPU",
        (Some(_), _) if !fallback_mode => "CPU",
        (Some(_), _) => "Equilibrado",
        _ => "—",
    }
    .to_string();

    LiveTelemetry {
        active: true,
        preview: false,
        game_name: s.game_name,
        elapsed_s: s.elapsed_s,
        total_frames,
        fps,
        low1_fps: low1,
        low01_fps: low01,
        frametime_ms: ft,
        gpu_pct,
        gpu_temp_c,
        gpu_clock_mhz,
        gpu_power_w,
        gpu_fan_pct,
        cpu_pct,
        cpu_temp_c,
        cpu_clock_mhz,
        cpu_power_w,
        vram_gb,
        ram_used_gb,
        ram_total_gb,
        graphics_api,
        resolution,
        fps_source: fps_source.to_string(),
        refresh_hz: crate::tweaks::current_refresh_hz(),
        bottleneck,
        stutters,
        stutter_ms,
        fallback_mode,
        history_ms,
    }
}

/// Formata o texto colorido (padrão RTSS `<C0=...>` / `<C1=...>`) quando o espelhamento RTSS opcional está ligado.
fn format_rtss_osd_text(t: &LiveTelemetry, cfg: &OverlayConfig, theme: &str) -> String {
    let (c_pri, c_sec) = match theme {
        "crimson-cyan" => ("FF2D55", "22D3EE"),
        "emerald-gold" => ("10B981", "F59E0B"),
        "cobalt-magenta" => ("3B82F6", "EC4899"),
        "amber-ice" => ("F59E0B", "38BDF8"),
        "lime-violet" => ("84CC16", "8B5CF6"),
        "teal-coral" => ("14B8A6", "FB7185"),
        "titanium-ember" => ("E2E8F0", "F43F5E"),
        _ => ("A855F7", "FF7A18"),
    };
    let mut out = format!("<C0={c_pri}><C1={c_sec}><C2=FFFFFF><C3=B8B2CC>");

    // Linha GPU
    let mut gpu_parts = Vec::new();
    if cfg.show_gpu_details {
        if let Some(temp) = t.gpu_temp_c {
            gpu_parts.push(format!("{:.0} C", temp));
        }
    }
    if let Some(load) = t.gpu_pct {
        gpu_parts.push(format!("{:.0}%", load));
    }
    if cfg.show_gpu_details {
        if let Some(clk) = t.gpu_clock_mhz {
            gpu_parts.push(format!("{clk} MHz"));
        }
        if let Some(w) = t.gpu_power_w {
            gpu_parts.push(format!("{:.0}W", w));
        }
    }
    if !gpu_parts.is_empty() {
        out.push_str(&format!("<C0>GPU  <C2>{}\n", gpu_parts.join("  ")));
    }

    // Linha MEM (VRAM)
    if cfg.show_ram {
        if let Some(vram) = t.vram_gb {
            out.push_str(&format!("<C0>MEM  <C2>{:.1} GB\n", vram));
        }
    }

    // Linha CPU
    let mut cpu_parts = Vec::new();
    if cfg.show_cpu_details {
        if let Some(temp) = t.cpu_temp_c {
            cpu_parts.push(format!("{:.0} C", temp));
        }
    }
    if let Some(load) = t.cpu_pct {
        cpu_parts.push(format!("{:.0}%", load));
    }
    if cfg.show_cpu_details {
        if let Some(clk) = t.cpu_clock_mhz {
            cpu_parts.push(format!("{clk} MHz"));
        }
    }
    if !cpu_parts.is_empty() {
        out.push_str(&format!("<C1>CPU  <C2>{}\n", cpu_parts.join("  ")));
    }

    // Linha RAM
    if cfg.show_ram {
        if let Some(ram) = t.ram_used_gb {
            out.push_str(&format!("<C1>RAM  <C2>{:.1} GB\n", ram));
        }
    }

    // Linha FPS / API
    let api_lbl = if cfg.show_api {
        t.graphics_api.as_deref().unwrap_or("FPS")
    } else {
        "FPS"
    };
    if t.fps > 0.0 {
        let mut line = format!("<C0>{api_lbl:<5}<C2>{:.0} FPS  <C3>{:.1} ms", t.fps, t.frametime_ms);
        if t.low1_fps > 0.0 {
            line.push_str(&format!("  <C1>1% {:.0}", t.low1_fps));
        }
        out.push_str(&line);
    } else {
        out.push_str(&format!("<C0>VONRYX <C3>Gargalo {}", t.bottleneck));
    }
    out
}

impl OverlayManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn runtime(&self) -> OverlayRuntime {
        let g = self.inner.lock().unwrap();
        let full = store::load_config();
        OverlayRuntime {
            config: full.overlay,
            theme: full.theme,
            refresh_hz: crate::tweaks::current_refresh_hz(),
            preview: g.preview,
            visible: g.visible,
        }
    }

    /// Snapshot não-destrutivo atual da telemetria ao vivo (para hidratação imediata ao abrir a janela overlay).
    pub fn current_telemetry(&self, cap: &capture::Shared) -> Option<LiveTelemetry> {
        let s = cap.lock().unwrap().peek_live_snapshot()?;
        let rtss = shared_mem::read_rtss_app(s.pid);
        let (total_frames, fps, low1, low01, ft, pm_gpu, stutters, stutter_ms, history_ms) = (
            s.total_frames,
            s.fps,
            s.low1_fps,
            s.low01_fps,
            s.frametime_ms,
            s.pm_gpu_pct,
            s.stutters,
            s.stutter_ms,
            s.history_ms.clone(),
        );
        Some(build_telemetry_payload(
            s,
            total_frames,
            fps,
            low1,
            low01,
            ft,
            pm_gpu,
            stutters,
            stutter_ms,
            history_ms,
            rtss.as_ref(),
            None,
            None,
        ))
    }

    fn emit_telemetry_now(&self, app: &AppHandle, cap: &capture::Shared) {
        if let Some(payload) = self.current_telemetry(cap) {
            let _ = app.emit_to("overlay", "overlay-telemetry", payload);
        }
    }

    pub fn set_preview(&self, app: &AppHandle, on: bool) -> OverlayRuntime {
        {
            let mut g = self.inner.lock().unwrap();
            g.preview = on;
            if on {
                g.hidden_by_hotkey = false;
            }
        }
        self.sync_window(app, None);
        let rt = self.runtime();
        let _ = app.emit("overlay-config", &rt);
        rt
    }

    pub fn clear_preview(&self, app: &AppHandle, game_pid: Option<u32>) {
        let changed = {
            let mut g = self.inner.lock().unwrap();
            let was = g.preview;
            g.preview = false;
            was
        };
        self.sync_window(app, game_pid);
        if changed {
            let rt = self.runtime();
            let _ = app.emit("overlay-config", &rt);
        }
    }

    pub fn apply_config(&self, app: &AppHandle, game_pid: Option<u32>) {
        let cfg = store::load_config().overlay;
        {
            let mut g = self.inner.lock().unwrap();
            let turned_off = g.last_enabled == Some(true) && !cfg.enabled;
            g.last_enabled = Some(cfg.enabled);
            if turned_off {
                g.forced_by_hotkey = false;
                g.hidden_by_hotkey = false;
            }
            if game_pid.is_some() && g.last_pid != game_pid {
                g.last_pid = game_pid;
                g.preview = false;
            }
        }
        self.sync_window(app, game_pid);
        let rt = self.runtime();
        let _ = app.emit("overlay-config", &rt);
    }

    /// Alterna o overlay a partir da bandeja (sempre fora da UI thread).
    pub fn toggle_visibility(&self, app: &AppHandle, game_pid: Option<u32>) {
        let hwnd_vis = app
            .get_webview_window("overlay")
            .is_some_and(|w| is_hwnd_visible(&w));
        {
            let mut g = self.inner.lock().unwrap();
            if g.visible || hwnd_vis {
                g.preview = false;
                g.forced_by_hotkey = false;
                g.last_pid = game_pid;
                if game_pid.is_some() {
                    g.hidden_by_hotkey = true;
                }
            } else {
                g.hidden_by_hotkey = false;
                g.last_pid = game_pid;
                if game_pid.is_some() {
                    g.preview = false;
                    g.forced_by_hotkey = true;
                } else {
                    g.preview = true;
                }
            }
        }
        self.sync_window(app, game_pid);
        let rt = self.runtime();
        let _ = app.emit("overlay-config", &rt);
    }

    /// Alterna o overlay pelo atalho global (`Alt+Shift+O`).
    /// Se não houver captura ativa mas um jogo/app real estiver em foco, inicia captura real
    /// no processo em primeiro plano em vez de mostrar a prévia simulada (144 FPS).
    pub fn toggle_from_hotkey(
        &self,
        app: &AppHandle,
        cap: &capture::Shared,
        games: &Arc<Mutex<Vec<Game>>>,
        fg: Option<ForegroundTarget>,
    ) {
        let hwnd_vis = app
            .get_webview_window("overlay")
            .is_some_and(|w| is_hwnd_visible(&w));
        let currently_visible = self.inner.lock().unwrap().visible || hwnd_vis;

        if currently_visible {
            if let Some(stopped_st) = capture::stop_if_ad_hoc(cap) {
                let _ = app.emit("capture-status", &stopped_st);
                {
                    let mut g = self.inner.lock().unwrap();
                    g.preview = false;
                    g.forced_by_hotkey = false;
                    g.hidden_by_hotkey = false;
                    g.last_pid = None;
                }
                self.sync_window(app, None);
                let rt = self.runtime();
                let _ = app.emit("overlay-config", &rt);
                logger::info("OVERLAY", "Alt+Shift+O -> escondeu overlay e encerrou captura avulsa");
                return;
            }

            let st = cap.lock().unwrap().status();
            let game_pid = st.active.then_some(st.pid);
            {
                let mut g = self.inner.lock().unwrap();
                g.preview = false;
                g.forced_by_hotkey = false;
                g.last_pid = game_pid;
                if game_pid.is_some() {
                    g.hidden_by_hotkey = true;
                }
            }
            self.sync_window(app, game_pid);
            let rt = self.runtime();
            let _ = app.emit("overlay-config", &rt);
            logger::info("OVERLAY", format!("Alt+Shift+O -> escondeu overlay (game_pid={game_pid:?})"));
            return;
        }

        // Overlay está escondido -> ativar
        let st = cap.lock().unwrap().status();
        if st.active {
            let game_pid = Some(st.pid);
            {
                let mut g = self.inner.lock().unwrap();
                g.preview = false;
                g.hidden_by_hotkey = false;
                g.forced_by_hotkey = true;
                g.last_pid = game_pid;
            }
            self.sync_window(app, game_pid);
            let rt = self.runtime();
            let _ = app.emit("overlay-config", &rt);
            self.emit_telemetry_now(app, cap);
            logger::info(
                "OVERLAY",
                format!("Alt+Shift+O -> exibiu overlay em captura ativa game={} pid={}", st.game_name, st.pid),
            );
            return;
        }

        // Sem captura ativa: se houver um jogo/app real em primeiro plano, inicia captura real nele
        if let Some(target) = fg {
            if !is_ignorable_shell_or_self(target.pid, &target.exe_name) {
                logger::info(
                    "OVERLAY",
                    format!(
                        "Alt+Shift+O -> iniciando captura no processo em foco pid={} exe={} title={}",
                        target.pid, target.exe_name, target.title
                    ),
                );
                let list = games.lock().unwrap().clone();
                match capture::start_for_foreground(cap, &list, target.pid, Some(target.title)) {
                    Ok(new_st) => {
                        let _ = app.emit("capture-status", &new_st);
                        let pid = new_st.active.then_some(new_st.pid);
                        {
                            let mut g = self.inner.lock().unwrap();
                            g.preview = false;
                            g.hidden_by_hotkey = false;
                            g.forced_by_hotkey = true;
                            g.last_pid = pid;
                        }
                        self.sync_window(app, pid);
                        let rt = self.runtime();
                        let _ = app.emit("overlay-config", &rt);
                        self.emit_telemetry_now(app, cap);
                    }
                    Err(e) => {
                        logger::error(
                            "OVERLAY",
                            format!("Alt+Shift+O -> falha ao capturar pid={}: {e}", target.pid),
                        );
                    }
                }
                return;
            }
        }

        // Em foco está o próprio VONRYX ou a área de trabalho -> exibe prévia visual
        {
            let mut g = self.inner.lock().unwrap();
            g.preview = true;
            g.hidden_by_hotkey = false;
            g.forced_by_hotkey = false;
            g.last_pid = None;
        }
        self.sync_window(app, None);
        let rt = self.runtime();
        let _ = app.emit("overlay-config", &rt);
        logger::info("OVERLAY", "Alt+Shift+O -> ativou previa (nenhum jogo em foco)");
    }

    pub fn cycle_style(&self, app: &AppHandle, game_pid: Option<u32>) {
        let mut cfg = store::load_config();
        let idx = STYLES.iter().position(|&s| s == cfg.overlay.style).unwrap_or(1);
        cfg.overlay.style = STYLES[(idx + 1) % STYLES.len()].to_string();
        let _ = store::save_config(&cfg);
        self.sync_window(app, game_pid);
        let rt = self.runtime();
        let _ = app.emit("overlay-config", &rt);
        let _ = app.emit("config-updated", &cfg);
    }

    fn sync_window(&self, app: &AppHandle, game_pid: Option<u32>) {
        let _wg = self.win_lock.lock().unwrap();
        let cfg = store::load_config().overlay;
        let in_game_focus = game_pid.is_some_and(|pid| pid != 0 && foreground_pid_for_check(Some(pid)) == pid);

        let (should_show, was_visible) = {
            let mut g = self.inner.lock().unwrap();
            let prev = g.visible;
            let want = g.preview
                || (in_game_focus && g.forced_by_hotkey)
                || (in_game_focus && cfg.enabled && !g.hidden_by_hotkey);
            g.visible = want;
            g.last_position = cfg.position.clone();
            (want, prev)
        };

        if should_show {
            let Some(win) = get_or_create_window(app, &cfg, in_game_focus) else {
                return;
            };
            let actually_visible = is_hwnd_visible(&win);
            if !was_visible || !actually_visible {
                apply_win32_overlay_styles(&win);
            }
            // Sempre confere o GetWindowRect real — se o canto, estilo ou monitor divergir, reposiciona na hora
            position_window(app, &win, &cfg, in_game_focus);
            if !was_visible || !actually_visible {
                show_no_activate(&win);
            }
        } else if let Some(win) = app.get_webview_window("overlay") {
            if was_visible || is_hwnd_visible(&win) {
                hide_window(&win);
            }
        }
        if should_show != was_visible {
            let rt = self.runtime();
            let _ = app.emit_to("overlay", "overlay-config", &rt);
        }
    }
}

pub fn init(app: &AppHandle, mgr: OverlayManager, cap: capture::Shared, games: Arc<Mutex<Vec<Game>>>) {
    // Criação lazy: não abre janela nem aloca WebView2 do overlay até que seja realmente necessário
    spawn_hotkeys(app.clone(), mgr.clone(), cap.clone(), games);
    spawn_telemetry_loop(app.clone(), mgr, cap);
}

fn get_or_create_window(app: &AppHandle, cfg: &OverlayConfig, in_game: bool) -> Option<WebviewWindow> {
    if let Some(w) = app.get_webview_window("overlay") {
        return Some(w);
    }
    let (base_w, base_h) = style_window_size(&cfg.style, cfg.scale);
    logger::info(
        "OVERLAY",
        format!("criando janela overlay lazy (pos={}, style={}, {base_w}x{base_h}, in_game={in_game})", cfg.position, cfg.style),
    );
    let w = match WebviewWindowBuilder::new(app, "overlay", WebviewUrl::App("index.html#overlay".into()))
        .title("VONRYX Overlay")
        .inner_size(base_w, base_h)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(false)
        .focused(false)
        .build()
    {
        Ok(win) => win,
        Err(e) => {
            logger::error("OVERLAY", format!("falha ao criar janela overlay: {e}"));
            return None;
        }
    };
    apply_win32_overlay_styles(&w);
    position_window(app, &w, cfg, in_game);
    Some(w)
}

fn apply_win32_overlay_styles(win: &WebviewWindow) {
    let _ = win.set_ignore_cursor_events(true);
    let _ = win.set_always_on_top(true);
    if let Ok(hwnd) = win.hwnd() {
        let h = hwnd.0 as isize;
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let next = ex | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
            if next != ex {
                SetWindowLongPtrW(h, GWL_EXSTYLE, next);
                SetWindowPos(
                    h,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }
}

fn is_hwnd_visible(win: &WebviewWindow) -> bool {
    win.hwnd()
        .map(|h| unsafe { IsWindowVisible(h.0 as isize) != 0 })
        .unwrap_or(false)
}

fn hide_window(win: &WebviewWindow) {
    if let Ok(hwnd) = win.hwnd() {
        unsafe {
            ShowWindow(hwnd.0 as isize, SW_HIDE);
        }
    }
    let _ = win.hide();
}

fn show_no_activate(win: &WebviewWindow) {
    let _ = win.set_ignore_cursor_events(true);
    if let Ok(hwnd) = win.hwnd() {
        let h = hwnd.0 as isize;
        unsafe {
            ShowWindow(h, SW_SHOWNOACTIVATE);
            SetWindowPos(
                h,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    } else {
        let _ = win.show();
    }
}

fn monitor_rect_for_overlay(app: &AppHandle, ov_hwnd: isize, in_game: bool) -> Option<(Rect, f64)> {
    let ref_hwnd = if in_game {
        let fg = unsafe { GetForegroundWindow() };
        if fg != 0 { fg } else { ov_hwnd }
    } else {
        app.get_webview_window("main")
            .and_then(|m| m.hwnd().ok())
            .map(|h| h.0 as isize)
            .unwrap_or(ov_hwnd)
    };

    let hmon = unsafe { MonitorFromWindow(ref_hwnd, MONITOR_DEFAULTTONEAREST) };
    if hmon == 0 {
        return None;
    }
    let mut info = MonitorInfo {
        cb_size: std::mem::size_of::<MonitorInfo>() as u32,
        rc_monitor: Rect::default(),
        rc_work: Rect::default(),
        dw_flags: 0,
    };
    if unsafe { GetMonitorInfoW(hmon, &mut info) } == 0 {
        return None;
    }
    let dpi = unsafe { GetDpiForWindow(ref_hwnd) };
    let scale = if dpi >= 96 { (dpi as f64) / 96.0 } else { 1.0 };
    // Em jogo fullscreen usa o monitor inteiro; na prévia usa rc_work para não cobrir a barra de tarefas
    let rc = if in_game { info.rc_monitor } else { info.rc_work };
    Some((rc, scale))
}

fn position_window(app: &AppHandle, win: &WebviewWindow, cfg: &OverlayConfig, in_game: bool) {
    let Ok(hwnd) = win.hwnd() else {
        return;
    };
    let h = hwnd.0 as isize;
    let Some((rc, scale)) = monitor_rect_for_overlay(app, h, in_game) else {
        return;
    };

    let (base_w, base_h) = style_window_size(&cfg.style, cfg.scale);
    let ww = (base_w * scale).round() as i32;
    let wh = (base_h * scale).round() as i32;
    let pad = (MARGIN * scale).round() as i32;
    let pos = cfg.position.as_str();

    let (x, y) = match pos {
        "top-right" => (rc.right - ww - pad, rc.top + pad),
        "bottom-left" => (rc.left + pad, rc.bottom - wh - pad),
        "bottom-right" => (rc.right - ww - pad, rc.bottom - wh - pad),
        _ => (rc.left + pad, rc.top + pad),
    };

    // Verifica se a janela já está na posição e tamanho exatos
    let mut cur = Rect::default();
    if unsafe { GetWindowRect(h, &mut cur) } != 0 {
        let cur_w = cur.right - cur.left;
        let cur_h = cur.bottom - cur.top;
        if (cur.left - x).abs() <= 2
            && (cur.top - y).abs() <= 2
            && (cur_w - ww).abs() <= 2
            && (cur_h - wh).abs() <= 2
        {
            return;
        }
    }

    logger::info(
        "OVERLAY",
        format!(
            "posicionando pos={pos} -> ({x},{y}) {ww}x{wh} (scale={scale:.2}, mon=[{},{}..{},{}], in_game={in_game})",
            rc.left, rc.top, rc.right, rc.bottom
        ),
    );

    let _ = win.set_size(PhysicalSize::new(ww as u32, wh as u32));
    let _ = win.set_position(PhysicalPosition::new(x, y));
    unsafe {
        SetWindowPos(
            h,
            HWND_TOPMOST,
            x,
            y,
            ww,
            wh,
            SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        );
    }
}

fn spawn_hotkeys(
    app: AppHandle,
    mgr: OverlayManager,
    cap: capture::Shared,
    games: Arc<Mutex<Vec<Game>>>,
) {
    std::thread::spawn(move || unsafe {
        let r1 = RegisterHotKey(0, HK_TOGGLE, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_O);
        let r2 = RegisterHotKey(0, HK_CYCLE, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_P);
        if r1 == 0 || r2 == 0 {
            logger::error(
                "OVERLAY",
                format!("falha ao registrar atalhos globais (Alt+Shift+O={}, Alt+Shift+P={})", r1 != 0, r2 != 0),
            );
        }
        if r1 == 0 && r2 == 0 {
            return;
        }
        let mut msg = Msg {
            hwnd: 0,
            message: 0,
            wparam: 0,
            lparam: 0,
            time: 0,
            pt: Point { x: 0, y: 0 },
        };
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            if msg.message == WM_HOTKEY {
                match msg.wparam as i32 {
                    HK_TOGGLE => {
                        // Captura a janela em foco imediatamente no instante do pressionamento
                        let fg = resolve_foreground_target();
                        if mgr
                            .hotkey_busy
                            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                            .is_err()
                        {
                            continue;
                        }
                        let app_c = app.clone();
                        let mgr_c = mgr.clone();
                        let cap_c = cap.clone();
                        let games_c = games.clone();
                        std::thread::spawn(move || {
                            let _guard = BusyGuard(mgr_c.hotkey_busy.clone());
                            mgr_c.toggle_from_hotkey(&app_c, &cap_c, &games_c, fg);
                        });
                    }
                    HK_CYCLE => {
                        let st = cap.lock().unwrap().status();
                        let pid = st.active.then_some(st.pid);
                        let app_c = app.clone();
                        let mgr_c = mgr.clone();
                        std::thread::spawn(move || {
                            mgr_c.cycle_style(&app_c, pid);
                        });
                    }
                    _ => {}
                }
            }
        }
    });
}

/// Tail compartilhado (`FILE_SHARE_ALL`) usado no modo não-elevado (UAC nativo via `--capture-relay`).
/// Se o overlay for ativado no meio da partida (backlog > 256 KB), pula direto para a cauda viva do CSV.
struct SharedCsvTail {
    path: PathBuf,
    offset: u64,
    header_parsed: bool,
    tracker: LiveTracker,
}

impl SharedCsvTail {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            offset: 0,
            header_parsed: false,
            tracker: LiveTracker::default(),
        }
    }

    fn poll(&mut self) {
        const CATCHUP_THRESHOLD: u64 = 256 * 1024;
        const TAIL_WINDOW: u64 = 128 * 1024;

        let Ok(mut f) = OpenOptions::new().read(true).share_mode(FILE_SHARE_ALL).open(&self.path) else {
            return;
        };
        let Ok(len) = f.metadata().map(|m| m.len()) else {
            return;
        };

        if !self.header_parsed {
            if len == 0 || f.seek(SeekFrom::Start(0)).is_err() {
                return;
            }
            let mut hdr_buf = vec![0u8; (len as usize).min(4096)];
            let Ok(n) = f.read(&mut hdr_buf) else {
                return;
            };
            hdr_buf.truncate(n);
            let Some(first_nl) = hdr_buf.iter().position(|&b| b == b'\n') else {
                return;
            };
            self.tracker.push_line(&String::from_utf8_lossy(&hdr_buf[..first_nl]));
            self.header_parsed = true;
            self.offset = (first_nl + 1) as u64;
        }

        if len <= self.offset {
            return;
        }
        let remaining = len - self.offset;
        if remaining > CATCHUP_THRESHOLD {
            let jump = len.saturating_sub(TAIL_WINDOW);
            if f.seek(SeekFrom::Start(jump)).is_err() {
                return;
            }
            let mut buf = vec![0u8; (len - jump) as usize];
            let Ok(n) = f.read(&mut buf) else {
                return;
            };
            buf.truncate(n);
            let Some(first_nl) = buf.iter().position(|&b| b == b'\n') else {
                return;
            };
            let Some(last_nl) = buf.iter().rposition(|&b| b == b'\n') else {
                return;
            };
            self.offset = jump + (last_nl + 1) as u64;
            if last_nl > first_nl {
                self.tracker.reset_window();
                for line in String::from_utf8_lossy(&buf[first_nl + 1..=last_nl]).lines() {
                    self.tracker.push_line(line);
                }
            }
            return;
        }

        if f.seek(SeekFrom::Start(self.offset)).is_err() {
            return;
        }
        let mut buf = vec![0u8; remaining as usize];
        let Ok(n) = f.read(&mut buf) else {
            return;
        };
        buf.truncate(n);
        let Some(last_nl) = buf.iter().rposition(|&b| b == b'\n') else {
            return;
        };
        self.offset += (last_nl + 1) as u64;
        for line in String::from_utf8_lossy(&buf[..=last_nl]).lines() {
            self.tracker.push_line(line);
        }
    }
}

fn spawn_telemetry_loop(app: AppHandle, mgr: OverlayManager, cap: capture::Shared) {
    std::thread::spawn(move || {
        let mut csv_tail: Option<SharedCsvTail> = None;
        let mut rtss_history: VecDeque<f64> = VecDeque::with_capacity(64);
        let mut rtss_history_pid: Option<u32> = None;
        let mut rtss_osd_active = false;

        loop {
            // 500ms (2 Hz, padrão Afterburner/RTSS): minimiza commits DWM/WebView2 sobre jogos DX12/Vulkan Independent Flip
            std::thread::sleep(Duration::from_millis(500));
            let snap = cap.lock().unwrap().live_snapshot();
            let cur_pid = snap.as_ref().map(|s| s.pid);

            {
                let mut g = mgr.inner.lock().unwrap();
                if cur_pid != g.last_pid {
                    g.last_pid = cur_pid;
                    g.hidden_by_hotkey = false;
                    g.forced_by_hotkey = false;
                    if cur_pid.is_some() {
                        g.preview = false;
                    }
                }
            }

            // Sincroniza visibilidade a cada 500ms (esconde instantaneamente no Alt+Tab e volta ao focar o jogo)
            mgr.sync_window(&app, cur_pid);

            let Some(s) = snap else {
                csv_tail = None;
                rtss_history.clear();
                rtss_history_pid = None;
                if rtss_osd_active {
                    shared_mem::clear_rtss_osd();
                    rtss_osd_active = false;
                }
                continue;
            };

            let visible = mgr.inner.lock().unwrap().visible;
            if !visible {
                if rtss_osd_active {
                    shared_mem::clear_rtss_osd();
                    rtss_osd_active = false;
                }
                continue;
            }

            let (total_frames, fps, low1, low01, ft, pm_gpu, stutters, stutter_ms, history_ms, tail_runtime) =
                if s.streamed {
                    csv_tail = None;
                    (
                        s.total_frames,
                        s.fps,
                        s.low1_fps,
                        s.low01_fps,
                        s.frametime_ms,
                        s.pm_gpu_pct,
                        s.stutters,
                        s.stutter_ms,
                        s.history_ms.clone(),
                        None,
                    )
                } else {
                    if csv_tail.as_ref().is_none_or(|t| t.path != s.csv) {
                        csv_tail = Some(SharedCsvTail::new(s.csv.clone()));
                    }
                    let t = csv_tail.as_mut().unwrap();
                    t.poll();
                    let rt = t.tracker.runtime();
                    let (a, b, c, d, e, f, g, h, hist) = t.tracker.take_tick();
                    (a, b, c, d, e, f, g, h, hist, rt)
                };

            let rtss = shared_mem::read_rtss_app(s.pid);
            if rtss_history_pid != Some(s.pid) {
                rtss_history.clear();
                rtss_history_pid = Some(s.pid);
            }
            if let Some(r) = rtss.as_ref() {
                if r.frametime_ms > 0.0 && r.frametime_ms < 500.0 {
                    if rtss_history.len() >= 60 {
                        rtss_history.pop_front();
                    }
                    rtss_history.push_back(r.frametime_ms);
                }
            }
            let rtss_hist_vec: Vec<f64> = rtss_history.iter().copied().collect();

            let payload = build_telemetry_payload(
                s,
                total_frames,
                fps,
                low1,
                low01,
                ft,
                pm_gpu,
                stutters,
                stutter_ms,
                history_ms,
                rtss.as_ref(),
                (!rtss_hist_vec.is_empty()).then_some(rtss_hist_vec.as_slice()),
                tail_runtime,
            );

            let full_cfg = store::load_config();
            if full_cfg.overlay.rtss_bridge {
                let text = format_rtss_osd_text(&payload, &full_cfg.overlay, &full_cfg.theme);
                rtss_osd_active = shared_mem::write_rtss_osd(&text);
            } else if rtss_osd_active {
                shared_mem::clear_rtss_osd();
                rtss_osd_active = false;
            }

            let _ = app.emit_to("overlay", "overlay-telemetry", payload);
        }
    });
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
    use std::io::Write;

    #[test]
    fn live_tracker_streams_lines_and_detects_stutter() {
        let mut tr = LiveTracker::default();
        tr.push_line("\u{feff}Application,ProcessID,SwapChainAddress,FrameTime,GPUBusy");
        for _ in 0..30 {
            tr.push_line("g.exe,1,0xA,8.0,7.5");
        }
        let (frames, fps, _, _, ft, gpu, stutters, st_ms, _) = tr.take_tick();
        assert_eq!(frames, 30);
        assert!((fps - 125.0).abs() < 0.2);
        assert!((ft - 8.0).abs() < 0.1);
        assert!(gpu.unwrap() > 90.0);
        assert_eq!(stutters, 0);
        assert!(st_ms.is_none());

        tr.push_line("g.exe,1,0xA,38.0,7.5");
        tr.push_line("g.exe,1,0xA,8.0,7.5");
        let (_, _, _, _, _, _, stutters2, st_ms2, _) = tr.take_tick();
        assert_eq!(stutters2, 1);
        assert_eq!(st_ms2, Some(38.0));
    }

    #[test]
    fn shared_csv_tail_reads_with_share_mode() {
        let tmp = std::env::temp_dir().join("vonryx_shared_tail_test.csv");
        {
            let mut f = std::fs::File::create(&tmp).unwrap();
            writeln!(f, "Application,ProcessID,SwapChainAddress,FrameTime,GPUBusy").unwrap();
            for _ in 0..20 {
                writeln!(f, "g.exe,1,0xA,10.0,9.0").unwrap();
            }
        }
        let mut tail = SharedCsvTail::new(tmp.clone());
        tail.poll();
        let (frames, fps, ..) = tail.tracker.take_tick();
        assert_eq!(frames, 20);
        assert!((fps - 100.0).abs() < 0.2);
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn shared_csv_tail_jumps_to_live_tail_on_large_backlog() {
        let tmp = std::env::temp_dir().join("vonryx_shared_tail_backlog_test.csv");
        {
            let mut f = std::fs::File::create(&tmp).unwrap();
            writeln!(f, "Application,ProcessID,SwapChainAddress,FrameTime,GPUBusy").unwrap();
            // >300 KB de frames antigos a ~30 FPS (loading/menu)
            for _ in 0..15000 {
                writeln!(f, "game_old.exe,1,0xA,33.3333,30.0000").unwrap();
            }
            // Cauda recente com frames ao vivo a ~125 FPS
            for _ in 0..400 {
                writeln!(f, "game_live.exe,1,0xA,8.0000,7.2000").unwrap();
            }
        }
        let mut tail = SharedCsvTail::new(tmp.clone());
        tail.poll();
        let (_, fps, _, _, ft, ..) = tail.tracker.take_tick();
        let _ = std::fs::remove_file(&tmp);
        assert!(fps > 115.0, "esperava FPS vivo (~125) ao pular backlog, veio {fps}");
        assert!(ft < 9.0, "esperava frametime vivo (~8ms), veio {ft}");
    }

    #[test]
    fn ignorable_shell_filter_blocks_self_and_explorer_but_allows_games() {
        assert!(is_ignorable_shell_or_self(0, "game.exe"));
        assert!(is_ignorable_shell_or_self(std::process::id(), "anything.exe"));
        assert!(is_ignorable_shell_or_self(42, "explorer.exe"));
        assert!(is_ignorable_shell_or_self(42, "VONRYX.exe"));
        assert!(!is_ignorable_shell_or_self(42, "VALORANT-Win64-Shipping.exe"));
        assert!(!is_ignorable_shell_or_self(42, "bf6.exe"));
    }
}
