//! Overlay transparente click-through (100% anti-cheat safe, sem injeção de DLL).
//!
//! - Criação lazy: a janela WebView2 `overlay` só é criada na primeira vez em que precisa aparecer.
//! - Só aparece automaticamente quando o jogo em captura está em primeiro plano (`GetForegroundWindow`),
//!   nunca por cima da janela do VONRYX ou da área de trabalho (salvo prévia manual ou atalho).
//! - Recebe frames em tempo real do pipe `--output_stdout` do PresentMon (via `capture::live_snapshot`),
//!   com fallback automático para PDH GPU/CPU/VRAM quando anti-cheat bloqueia frames.
//! - Atalhos globais nativos via Win32 `RegisterHotKey`:
//!   - `Alt + Shift + O` → Mostrar / esconder overlay
//!   - `Alt + Shift + P` → Alternar entre os 5 estilos (01..05)

use crate::capture::{self, LiveTracker};
use crate::logger;
use crate::store::{self, OverlayConfig};
use serde::Serialize;
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const OVERLAY_W: f64 = 480.0;
const OVERLAY_H: f64 = 290.0;
const MARGIN: f64 = 14.0;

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

const MOD_ALT: u32 = 0x0001;
const MOD_SHIFT: u32 = 0x0004;
const MOD_NOREPEAT: u32 = 0x4000;
const VK_O: u32 = 0x4F;
const VK_P: u32 = 0x50;
const WM_HOTKEY: u32 = 0x0312;
const HK_TOGGLE: i32 = 1;
const HK_CYCLE: i32 = 2;

const FILE_SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
const STYLES: [&str; 5] = ["01", "02", "03", "04", "05"];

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
    fn RegisterHotKey(hwnd: isize, id: i32, modifiers: u32, vk: u32) -> i32;
    fn GetMessageW(msg: *mut Msg, hwnd: isize, min: u32, max: u32) -> i32;
}

fn foreground_pid() -> u32 {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd == 0 {
            return 0;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid
    }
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
    pub cpu_pct: Option<f64>,
    pub vram_gb: Option<f64>,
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
}

#[derive(Clone, Default)]
pub struct OverlayManager {
    inner: Arc<Mutex<Inner>>,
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
            preview: g.preview,
            visible: g.visible,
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
        if !cfg.enabled {
            let mut g = self.inner.lock().unwrap();
            g.preview = false;
            g.forced_by_hotkey = false;
            g.hidden_by_hotkey = false;
        }
        self.sync_window(app, game_pid);
        let rt = self.runtime();
        let _ = app.emit("overlay-config", &rt);
    }

    pub fn toggle_visibility(&self, app: &AppHandle, game_pid: Option<u32>) {
        let hwnd_vis = app
            .get_webview_window("overlay")
            .is_some_and(|w| is_hwnd_visible(&w));
        {
            let mut g = self.inner.lock().unwrap();
            if g.visible || hwnd_vis {
                g.preview = false;
                g.forced_by_hotkey = false;
                if game_pid.is_some() {
                    g.hidden_by_hotkey = true;
                }
            } else {
                g.hidden_by_hotkey = false;
                if game_pid.is_some() {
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
        let cfg = store::load_config().overlay;
        let in_game_focus = game_pid.is_some_and(|pid| pid != 0 && foreground_pid() == pid);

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
            let Some(win) = get_or_create_window(app, &cfg.position, in_game_focus) else {
                return;
            };
            let actually_visible = is_hwnd_visible(&win);
            if !was_visible || !actually_visible {
                apply_win32_overlay_styles(&win);
            }
            // Sempre confere o GetWindowRect real — se o canto ou monitor divergir, reposiciona na hora
            position_window(app, &win, &cfg.position, in_game_focus);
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

pub fn init(app: &AppHandle, mgr: OverlayManager, cap: capture::Shared) {
    // Criação lazy: não abre janela nem aloca WebView2 do overlay até que seja realmente necessário
    spawn_hotkeys(app.clone(), mgr.clone(), cap.clone());
    spawn_telemetry_loop(app.clone(), mgr, cap);
}

fn get_or_create_window(app: &AppHandle, pos: &str, in_game: bool) -> Option<WebviewWindow> {
    if let Some(w) = app.get_webview_window("overlay") {
        return Some(w);
    }
    logger::info("OVERLAY", format!("criando janela overlay lazy (pos={pos}, in_game={in_game})"));
    let w = match WebviewWindowBuilder::new(app, "overlay", WebviewUrl::App("index.html#overlay".into()))
        .title("VONRYX Overlay")
        .inner_size(OVERLAY_W, OVERLAY_H)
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
    position_window(app, &w, pos, in_game);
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

fn position_window(app: &AppHandle, win: &WebviewWindow, pos: &str, in_game: bool) {
    let Ok(hwnd) = win.hwnd() else {
        return;
    };
    let h = hwnd.0 as isize;
    let Some((rc, scale)) = monitor_rect_for_overlay(app, h, in_game) else {
        return;
    };

    let ww = (OVERLAY_W * scale).round() as i32;
    let wh = (OVERLAY_H * scale).round() as i32;
    let pad = (MARGIN * scale).round() as i32;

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
        if (cur.left - x).abs() <= 2 && (cur.top - y).abs() <= 2 && (cur_w - ww).abs() <= 2 && (cur_h - wh).abs() <= 2 {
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

fn spawn_hotkeys(app: AppHandle, mgr: OverlayManager, cap: capture::Shared) {
    std::thread::spawn(move || unsafe {
        let r1 = RegisterHotKey(0, HK_TOGGLE, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_O);
        let r2 = RegisterHotKey(0, HK_CYCLE, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_P);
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
                let st = cap.lock().unwrap().status();
                let pid = st.active.then_some(st.pid);
                match msg.wparam as i32 {
                    HK_TOGGLE => mgr.toggle_visibility(&app, pid),
                    HK_CYCLE => mgr.cycle_style(&app, pid),
                    _ => {}
                }
            }
        }
    });
}

/// Tail compartilhado (`FILE_SHARE_ALL`) usado apenas no modo não-elevado (UAC via PowerShell).
struct SharedCsvTail {
    path: PathBuf,
    offset: u64,
    tracker: LiveTracker,
}

impl SharedCsvTail {
    fn new(path: PathBuf) -> Self {
        Self { path, offset: 0, tracker: LiveTracker::default() }
    }

    fn poll(&mut self) {
        let Ok(mut f) = OpenOptions::new().read(true).share_mode(FILE_SHARE_ALL).open(&self.path) else {
            return;
        };
        let Ok(len) = f.metadata().map(|m| m.len()) else {
            return;
        };
        if len <= self.offset || f.seek(SeekFrom::Start(self.offset)).is_err() {
            return;
        }
        let to_read = (len - self.offset).min(512 * 1024) as usize;
        let mut buf = vec![0u8; to_read];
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
        let mut prev_pid: Option<u32> = None;

        loop {
            std::thread::sleep(Duration::from_millis(500));
            let snap = cap.lock().unwrap().live_snapshot();
            let cur_pid = snap.as_ref().map(|s| s.pid);

            if cur_pid != prev_pid {
                let mut g = mgr.inner.lock().unwrap();
                g.hidden_by_hotkey = false;
                g.forced_by_hotkey = false;
                prev_pid = cur_pid;
            }

            // Sincroniza visibilidade a cada 500ms (esconde instantaneamente no Alt+Tab e volta ao focar o jogo)
            mgr.sync_window(&app, cur_pid);

            let Some(s) = snap else {
                csv_tail = None;
                continue;
            };

            let visible = mgr.inner.lock().unwrap().visible;
            if !visible {
                continue;
            }

            let (total_frames, fps, low1, low01, ft, pm_gpu, stutters, stutter_ms, history_ms) = if s.streamed {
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
                    s.history_ms,
                )
            } else {
                if csv_tail.as_ref().is_none_or(|t| t.path != s.csv) {
                    csv_tail = Some(SharedCsvTail::new(s.csv.clone()));
                }
                let t = csv_tail.as_mut().unwrap();
                t.poll();
                t.tracker.take_tick()
            };

            let gpu_pct = pm_gpu.or_else(|| s.sys.and_then(|x| x.gpu_pct).map(round1));
            let cpu_pct = s.sys.map(|x| round1(x.cpu_pct));
            let vram_gb = s.sys.and_then(|x| x.vram_gb).map(round2);
            let warmup_s = if s.streamed { 6 } else { 12 };
            let fallback_mode = s.fallback_active || (total_frames == 0 && s.elapsed_s >= warmup_s);

            let bottleneck = match (gpu_pct, cpu_pct) {
                (Some(g), _) if g >= 85.0 => "GPU",
                (Some(g), Some(c)) if g < 65.0 && c >= 70.0 => "CPU",
                (Some(_), _) if !fallback_mode => "CPU",
                (Some(_), _) => "Equilibrado",
                _ => "—",
            }
            .to_string();

            let payload = LiveTelemetry {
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
                cpu_pct,
                vram_gb,
                bottleneck,
                stutters,
                stutter_ms,
                fallback_mode,
                history_ms,
            };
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
}
