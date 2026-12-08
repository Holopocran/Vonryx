//! Monitoramento de jogos em execução e captura de frames via PresentMon.

use crate::games::Game;
use crate::logger;
use crate::metrics;
use crate::store::{self, Session};
use crate::telemetry::{self, SysSample, SysSampler};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FILE_SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
const SESSION_NAME: &str = "VONRYX";
/// Intervalo mínimo entre tentativas de reiniciar o daemon PresentMon em standby quando ocioso.
const DAEMON_RETRY_COOLDOWN: Duration = Duration::from_secs(30);
/// Processos de sistema/interface excluídos do fluxo standby do PresentMon para manter CPU ~0% em repouso.
const STANDBY_EXCLUDES: &[&str] = &[
    "dwm.exe",
    "vonryx.exe",
    "msedgewebview2.exe",
    "explorer.exe",
    "searchhost.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "textinputhost.exe",
    "azoth launcher.exe",
];
/// Processo do jogo precisa usar pelo menos isso de RAM para ser considerado "carregado".
const MIN_GAME_MEM: u64 = 400 * 1024 * 1024;
/// Limite reduzido quando o usuário clicou explicitamente em "Jogar" pelo VONRYX (cobre jogos leves/indies).
const LAUNCHED_MIN_GAME_MEM: u64 = 64 * 1024 * 1024;
/// Sessões com menos frames que isso são descartadas (ex.: abriu e fechou o jogo).
const MIN_FRAMES: usize = 600;

#[derive(Debug, Clone, Serialize, Default)]
pub struct CaptureStatus {
    pub active: bool,
    pub game_name: String,
    pub exe: String,
    pub pid: u32,
    pub elapsed_s: u64,
    pub elevated: bool,
    pub last_error: String,
    /// True quando o PresentMon foi bloqueado (ex.: anti-cheat) e o coletor GPU/CPU/VRAM assumiu
    pub fallback_active: bool,
    /// True quando iniciada sob demanda via atalho em processo fora da biblioteca (não grava sessão no histórico)
    #[serde(default)]
    pub ad_hoc: bool,
}

/// Instantâneo leve de telemetria ao vivo para o overlay (sem tocar em disco nem disputar lock do CSV).
#[derive(Debug, Clone)]
pub struct LiveSnapshot {
    pub pid: u32,
    pub game_name: String,
    pub csv: PathBuf,
    pub elapsed_s: u64,
    pub fallback_active: bool,
    pub streamed: bool,
    pub total_frames: usize,
    pub fps: f64,
    pub low1_fps: f64,
    pub low01_fps: f64,
    pub frametime_ms: f64,
    pub pm_gpu_pct: Option<f64>,
    pub stutters: usize,
    pub stutter_ms: Option<f64>,
    pub history_ms: Vec<f64>,
    pub runtime: Option<String>,
    pub sys: Option<SysSample>,
}

const SWAP_WINDOW: usize = 120;

/// Acumulador em memória alimentado em tempo real pelo pipe `--output_stdout` do PresentMon.
#[derive(Default)]
pub struct LiveTracker {
    i_ft: Option<usize>,
    i_gpu: Option<usize>,
    i_swap: Option<usize>,
    i_runtime: Option<usize>,
    runtime: Option<String>,
    swap_recent: VecDeque<String>,
    swap_counts: HashMap<String, usize>,
    main_swap: Option<String>,
    main_swap_at: Option<Instant>,
    window_ft: VecDeque<f64>,
    window_gpu: VecDeque<f64>,
    history_ms: VecDeque<f64>,
    cached_median: f64,
    stutters: usize,
    total_frames: usize,
    /// Acumuladores do intervalo atual (~500ms) para a curva e detecção de stutter instantâneo
    bucket_sum: f64,
    bucket_cnt: usize,
    pending_stutter_ms: Option<f64>,
    last_frame_at: Option<Instant>,
}

impl LiveTracker {
    fn col(header: &[&str], names: &[&str]) -> Option<usize> {
        names
            .iter()
            .find_map(|n| header.iter().position(|h| h.trim().eq_ignore_ascii_case(n)))
    }

    /// Limpa janelas móveis preservando o cabeçalho já parseado (usado no catch-up rápido do CSV).
    pub fn reset_window(&mut self) {
        self.swap_recent.clear();
        self.swap_counts.clear();
        self.main_swap = None;
        self.main_swap_at = None;
        self.window_ft.clear();
        self.window_gpu.clear();
        self.history_ms.clear();
        self.cached_median = 0.0;
        self.bucket_sum = 0.0;
        self.bucket_cnt = 0;
        self.pending_stutter_ms = None;
    }

    pub fn push_line(&mut self, raw: &str) {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            return;
        }
        if self.i_ft.is_none() {
            let header: Vec<&str> = line.split(',').collect();
            self.i_ft = Self::col(&header, &["FrameTime", "MsBetweenPresents"]);
            self.i_gpu = Self::col(&header, &["GPUBusy", "MsGPUActive"]);
            self.i_swap = Self::col(&header, &["SwapChainAddress"]);
            self.i_runtime = Self::col(&header, &["PresentRuntime", "Runtime"]);
            return;
        }
        let Some(i_ft) = self.i_ft else { return };
        let cols: Vec<&str> = line.split(',').collect();
        let Some(ft) = cols.get(i_ft).and_then(|v| v.trim().parse::<f64>().ok()) else {
            return;
        };
        if !(ft > 0.0 && ft < 5000.0) {
            return;
        }
        let now = Instant::now();
        if let Some(i_swap) = self.i_swap {
            if let Some(sw) = cols.get(i_swap) {
                let sw = sw.trim();
                let mut switched_swap = false;
                // Se a swapchain principal anterior ficou muda (>1,5s), troca imediatamente para a nova
                // (ex.: Alt+Tab, troca tela cheia/janela ou recriação de swapchain em DX12/Vulkan).
                if self.main_swap.as_deref().is_some_and(|m| m != sw)
                    && self
                        .main_swap_at
                        .is_some_and(|t| now.saturating_duration_since(t) > Duration::from_millis(1500))
                {
                    self.swap_recent.clear();
                    self.swap_counts.clear();
                    self.main_swap = Some(sw.to_string());
                    switched_swap = true;
                }

                self.swap_recent.push_back(sw.to_string());
                *self.swap_counts.entry(sw.to_string()).or_insert(0) += 1;
                if self.swap_recent.len() > SWAP_WINDOW {
                    if let Some(old) = self.swap_recent.pop_front() {
                        if let Some(c) = self.swap_counts.get_mut(&old) {
                            *c = c.saturating_sub(1);
                            if *c == 0 {
                                self.swap_counts.remove(&old);
                            }
                        }
                    }
                }

                let best = self
                    .swap_counts
                    .iter()
                    .max_by_key(|(_, c)| *c)
                    .map(|(k, c)| (k.as_str(), *c));
                if let Some((best_sw, best_cnt)) = best {
                    let cur_cnt = self
                        .main_swap
                        .as_deref()
                        .and_then(|m| self.swap_counts.get(m).copied())
                        .unwrap_or(0);
                    if self.main_swap.is_none()
                        || (self.main_swap.as_deref() != Some(best_sw) && best_cnt > cur_cnt.saturating_add(8))
                    {
                        if self.main_swap.is_some() {
                            switched_swap = true;
                        }
                        self.main_swap = Some(best_sw.to_string());
                    }
                }
                if switched_swap {
                    self.window_ft.clear();
                    self.window_gpu.clear();
                    self.bucket_sum = 0.0;
                    self.bucket_cnt = 0;
                    self.pending_stutter_ms = None;
                }
                if self.main_swap.as_deref() != Some(sw) {
                    return;
                }
                self.main_swap_at = Some(now);
            }
        }

        self.total_frames += 1;
        self.last_frame_at = Some(now);
        if self.runtime.is_none() {
            if let Some(i_rt) = self.i_runtime {
                if let Some(rt) = cols.get(i_rt).map(|v| v.trim()) {
                    if !rt.is_empty() && !rt.eq_ignore_ascii_case("other") && !rt.eq_ignore_ascii_case("unknown") {
                        self.runtime = Some(rt.to_string());
                    }
                }
            }
        }

        // Ignora pausas longas (>500ms, ex.: Alt+Tab ou loading congelado) na janela viva de FPS
        if ft >= 500.0 {
            return;
        }

        self.bucket_sum += ft;
        self.bucket_cnt += 1;
        // Janela de 2000 frames: garante 1% e 0,1% Low precisos mesmo em monitores 200–360 Hz
        if self.window_ft.len() >= 2000 {
            self.window_ft.pop_front();
        }
        self.window_ft.push_back(ft);

        if let Some(i_gpu) = self.i_gpu {
            if let Some(gb) = cols.get(i_gpu).and_then(|v| v.trim().parse::<f64>().ok()) {
                if gb >= 0.0 && gb <= ft * 1.5 {
                    if self.window_gpu.len() >= 360 {
                        self.window_gpu.pop_front();
                    }
                    self.window_gpu.push_back((gb / ft * 100.0).clamp(0.0, 100.0));
                }
            }
        }

        if self.cached_median > 0.0 && ft > self.cached_median * 2.5 && ft > 25.0 {
            self.stutters += 1;
            self.pending_stutter_ms = Some(self.pending_stutter_ms.unwrap_or(0.0).max(ft));
        }
    }

    fn compute_stats(&self) -> Option<(f64, f64, f64, f64, Option<f64>, Option<f64>)> {
        let stale = self
            .last_frame_at
            .map(|t| t.elapsed() > Duration::from_secs(3))
            .unwrap_or(true);
        if self.window_ft.is_empty() || stale {
            return None;
        }

        // Calcula FPS numa janela móvel limpa de ~1 segundo (igual RTSS / Adrenalin / CapFrameX)
        let mut win_ms = 0.0;
        let mut win_n = 0usize;
        for &ft_v in self.window_ft.iter().rev() {
            win_ms += ft_v;
            win_n += 1;
            if win_ms >= 1000.0 {
                break;
            }
        }
        let ft = if win_n > 0 { win_ms / win_n as f64 } else { 0.0 };
        let fps = if ft > 0.0 { 1000.0 / ft } else { 0.0 };

        let mut sorted: Vec<f64> = self.window_ft.iter().copied().collect();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let median = (sorted.len() >= 12).then(|| sorted[sorted.len() / 2]);
        let p99 = sorted[((0.99 * (sorted.len() - 1) as f64).round() as usize).min(sorted.len() - 1)];
        let p999 = sorted[((0.999 * (sorted.len() - 1) as f64).round() as usize).min(sorted.len() - 1)];
        let low1 = if p99 > 0.0 { 1000.0 / p99 } else { 0.0 };
        let low01 = if p999 > 0.0 { 1000.0 / p999 } else { 0.0 };

        let gpu_pct = (!self.window_gpu.is_empty()).then(|| {
            let sum: f64 = self.window_gpu.iter().sum();
            round1(sum / self.window_gpu.len() as f64)
        });

        Some((round1(fps), round1(low1), round1(low01), round1(ft), gpu_pct, median))
    }

    pub fn runtime(&self) -> Option<String> {
        self.runtime.clone()
    }

    /// Leitura não-destrutiva das métricas atuais (para exibir instantaneamente ao abrir o overlay pelo atalho).
    pub fn peek(&self) -> (usize, f64, f64, f64, f64, Option<f64>, usize, Option<f64>, Vec<f64>) {
        let Some((fps, low1, low01, ft, gpu_pct, _)) = self.compute_stats() else {
            return (
                self.total_frames,
                0.0,
                0.0,
                0.0,
                0.0,
                None,
                self.stutters,
                None,
                self.history_ms.iter().copied().collect(),
            );
        };
        (
            self.total_frames,
            fps,
            low1,
            low01,
            ft,
            gpu_pct,
            self.stutters,
            None,
            self.history_ms.iter().copied().collect(),
        )
    }

    /// Consome o bucket atual (~500ms) e retorna as métricas instantâneas + curva atualizada.
    pub fn take_tick(&mut self) -> (usize, f64, f64, f64, f64, Option<f64>, usize, Option<f64>, Vec<f64>) {
        if self.bucket_cnt > 0 {
            let avg = self.bucket_sum / self.bucket_cnt as f64;
            let point = self.pending_stutter_ms.unwrap_or(avg);
            if self.history_ms.len() >= 60 {
                self.history_ms.pop_front();
            }
            self.history_ms.push_back(round1(point));
            self.bucket_sum = 0.0;
            self.bucket_cnt = 0;
        }

        let stutter_ms = self.pending_stutter_ms.take().map(round1);

        let Some((fps, low1, low01, ft, gpu_pct, median)) = self.compute_stats() else {
            return (
                self.total_frames,
                0.0,
                0.0,
                0.0,
                0.0,
                None,
                self.stutters,
                stutter_ms,
                self.history_ms.iter().copied().collect(),
            );
        };
        if let Some(m) = median {
            self.cached_median = m;
        }

        (
            self.total_frames,
            fps,
            low1,
            low01,
            ft,
            gpu_pct,
            self.stutters,
            stutter_ms,
            self.history_ms.iter().copied().collect(),
        )
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

struct ActiveSink {
    target_pid: u32,
    header_written: bool,
    writer: Option<BufWriter<File>>,
    tracker: Arc<Mutex<LiveTracker>>,
    last_flush: Instant,
    frames: usize,
}

/// Roteia o fluxo `--output_stdout` do PresentMon standby para a captura ativa filtrando por `ProcessID`,
/// mantendo o cabeçalho em cache entre jogos sem precisar recriar a sessão ETW.
struct CsvPidRouter {
    header: Option<String>,
    i_pid: Option<usize>,
}

impl CsvPidRouter {
    fn new() -> Self {
        Self { header: None, i_pid: None }
    }

    fn process_line(&mut self, raw: &str, sink: &mut Option<ActiveSink>) -> bool {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            return false;
        }
        if self.header.is_none() {
            let cols: Vec<&str> = line.split(',').collect();
            let i_pid = LiveTracker::col(&cols, &["ProcessID"]);
            let i_ft = LiveTracker::col(&cols, &["FrameTime", "MsBetweenPresents"]);
            if i_pid.is_some() && i_ft.is_some() {
                self.header = Some(line.to_string());
                self.i_pid = i_pid;
                if let Some(s) = sink.as_mut() {
                    if !s.header_written {
                        if let Some(w) = s.writer.as_mut() {
                            let _ = writeln!(w, "{line}");
                            let _ = w.flush();
                        }
                        if let Ok(mut g) = s.tracker.lock() {
                            g.push_line(line);
                        }
                        s.header_written = true;
                    }
                }
            }
            return false;
        }

        let Some(s) = sink.as_mut() else {
            return false;
        };
        let Some(i_pid) = self.i_pid else {
            return false;
        };
        let Some(pid_str) = line.split(',').nth(i_pid) else {
            return false;
        };
        let Ok(row_pid) = pid_str.trim().parse::<u32>() else {
            return false;
        };
        if row_pid != s.target_pid {
            return false;
        }

        if !s.header_written {
            if let Some(hdr) = &self.header {
                if let Some(w) = s.writer.as_mut() {
                    let _ = writeln!(w, "{hdr}");
                }
                if let Ok(mut g) = s.tracker.lock() {
                    g.push_line(hdr);
                }
                s.header_written = true;
            }
        }
        if let Some(w) = s.writer.as_mut() {
            let _ = writeln!(w, "{line}");
            if s.last_flush.elapsed() >= Duration::from_millis(250) {
                let _ = w.flush();
                s.last_flush = Instant::now();
            }
        }
        if let Ok(mut g) = s.tracker.lock() {
            g.push_line(line);
        }
        s.frames += 1;
        true
    }
}

/// Sessão persistente do PresentMon iniciada antes de qualquer jogo abrir.
/// Evita `StartTraceW() -> ERROR_ACCESS_DENIED` em jogos com EA AntiCheat / Javelin (Issue #573 do Intel PresentMon)
/// e elimina latência ao ativar o overlay pelo atalho.
struct PmDaemon {
    child: Child,
    sink: Arc<Mutex<Option<ActiveSink>>>,
    reader_handle: Option<JoinHandle<()>>,
    stderr_handle: Option<JoinHandle<()>>,
    last_stderr: Arc<Mutex<String>>,
}

impl PmDaemon {
    fn start(pm: &std::path::Path) -> Result<Self, String> {
        let mut args: Vec<String> = vec![
            "--output_stdout".into(),
            "--session_name".into(),
            SESSION_NAME.into(),
            "--stop_existing_session".into(),
            "--no_console_stats".into(),
            "--no_track_input".into(),
            "--set_circular_buffer_size".into(),
            "32768".into(),
            "--v2_metrics".into(),
        ];
        for exe in STANDBY_EXCLUDES {
            args.push("--exclude".into());
            args.push((*exe).into());
        }

        let mut child = Command::new(pm)
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Falha ao iniciar PresentMon: {e}"))?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let sink: Arc<Mutex<Option<ActiveSink>>> = Arc::new(Mutex::new(None));
        let sink_bg = sink.clone();
        let last_stderr = Arc::new(Mutex::new(String::new()));
        let last_stderr_bg = last_stderr.clone();

        let reader_handle = std::thread::spawn(move || {
            let Some(out) = stdout else { return };
            let mut router = CsvPidRouter::new();
            let reader = BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(mut guard) = sink_bg.lock() {
                    router.process_line(&line, &mut guard);
                }
            }
            // Se o PresentMon encerrar durante uma captura, garante flush do CSV em aberto
            if let Ok(mut guard) = sink_bg.lock() {
                if let Some(mut s) = guard.take() {
                    if let Some(mut w) = s.writer.take() {
                        let _ = w.flush();
                    }
                }
            }
        });

        let stderr_handle = std::thread::spawn(move || {
            let Some(err) = stderr else { return };
            let reader = BufReader::new(err);
            for line in reader.lines().map_while(Result::ok) {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if trimmed.to_ascii_lowercase().starts_with("error:") {
                    logger::warn("CAPTURE", format!("PresentMon: {trimmed}"));
                    if let Ok(mut g) = last_stderr_bg.lock() {
                        *g = trimmed.to_string();
                    }
                } else {
                    logger::info("CAPTURE", format!("PresentMon stderr: {trimmed}"));
                }
            }
        });

        logger::info("CAPTURE", "PresentMon standby iniciado (sessao ETW pronta)");
        Ok(Self {
            child,
            sink,
            reader_handle: Some(reader_handle),
            stderr_handle: Some(stderr_handle),
            last_stderr,
        })
    }

    /// Verifica se o daemon ainda está vivo. Se já saiu, retorna `Some((status_str, stderr_msg))`.
    fn poll_exited(&mut self) -> Option<(String, String)> {
        match self.child.try_wait() {
            Ok(Some(status)) => {
                if let Some(h) = self.stderr_handle.take() {
                    let _ = h.join();
                }
                if let Some(h) = self.reader_handle.take() {
                    let _ = h.join();
                }
                let err = self.last_stderr.lock().map(|g| g.clone()).unwrap_or_default();
                Some((format!("{status}"), err))
            }
            Ok(None) => None,
            Err(e) => Some((format!("try_wait_err={e}"), String::new())),
        }
    }

    fn attach(&self, target_pid: u32, csv: &std::path::Path, tracker: Arc<Mutex<LiveTracker>>) {
        let writer = File::create(csv).ok().map(BufWriter::new);
        let mut g = self.sink.lock().unwrap();
        if let Some(mut prev) = g.take() {
            if let Some(mut w) = prev.writer.take() {
                let _ = w.flush();
            }
        }
        *g = Some(ActiveSink {
            target_pid,
            header_written: false,
            writer,
            tracker,
            last_flush: Instant::now(),
            frames: 0,
        });
    }

    fn detach(&self) -> usize {
        let mut g = self.sink.lock().unwrap();
        if let Some(mut s) = g.take() {
            if let Some(mut w) = s.writer.take() {
                let _ = w.flush();
            }
            return s.frames;
        }
        0
    }

    fn stop(mut self, pm: &std::path::Path) {
        let _ = self.detach();
        let _ = Command::new(pm)
            .args(["--terminate_existing_session", "--session_name", SESSION_NAME])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        let deadline = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < deadline {
            if self.child.try_wait().ok().flatten().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(h) = self.reader_handle.take() {
            let _ = h.join();
        }
        if let Some(h) = self.stderr_handle.take() {
            let _ = h.join();
        }
        logger::info("CAPTURE", "PresentMon standby encerrado");
    }
}

impl Drop for PmDaemon {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn friendly_pm_error(stderr: &str) -> String {
    let low = stderr.to_ascii_lowercase();
    if low.contains("access denied") || low.contains("failed to start trace session") {
        "Anti-cheat bloqueou a leitura de FPS — mantenha o VONRYX aberto antes de iniciar o jogo".into()
    } else if !stderr.trim().is_empty() {
        format!("Leitura de FPS indisponível ({})", stderr.trim())
    } else {
        String::new()
    }
}

struct Active {
    game: Game,
    exe: String,
    pid: u32,
    csv: PathBuf,
    stop_file: Option<PathBuf>,
    done_file: Option<PathBuf>,
    daemon_attached: bool,
    relay_attached: bool,
    live_tracker: Option<Arc<Mutex<LiveTracker>>>,
    sampler: Option<SysSampler>,
    _boost: Option<ActiveGameBoost>,
    fallback_active: bool,
    save_session: bool,
    /// Reabre a janela principal automaticamente ao encerrar (quando iniciado pelo VONRYX).
    restore_on_exit: bool,
    started: Instant,
    started_at: String,
}

/// Boost em tempo real aplicado ao processo do jogo quando o usuário ativou a otimização para ele.
/// Restaura automaticamente a resolução de timer (1 ms) e o plano de energia ao fechar o jogo.
struct ActiveGameBoost {
    timer_1ms: bool,
    prev_power_guid: Option<String>,
}

const PROCESS_SET_INFORMATION: u32 = 0x0200;
const PROCESS_SYNCHRONIZE: u32 = 0x0010_0000;
const WAIT_TIMEOUT: u32 = 0x0000_0102;
const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
const HIGH_PRIORITY_CLASS: u32 = 0x0000_0080;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut std::ffi::c_void;
    fn SetPriorityClass(process: *mut std::ffi::c_void, priority_class: u32) -> i32;
    fn WaitForSingleObject(handle: *mut std::ffi::c_void, milliseconds: u32) -> u32;
    fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
}

fn is_pid_alive_fast(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            // Se um anti-cheat negar SYNCHRONIZE, assume vivo para não encerrar cedo
            return std::io::Error::last_os_error().raw_os_error() == Some(5);
        }
        let alive = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        CloseHandle(h);
        alive
    }
}

#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(period: u32) -> u32;
    fn timeEndPeriod(period: u32) -> u32;
}

impl ActiveGameBoost {
    fn acquire(game_id: &str, pid: u32) -> Option<Self> {
        let cfg = crate::game_optimizer::load_runtime_boost(game_id)?;
        let mut applied_any = false;

        let prio_class = match cfg.cpu_priority.as_str() {
            "high" => Some(HIGH_PRIORITY_CLASS),
            "above_normal" => Some(ABOVE_NORMAL_PRIORITY_CLASS),
            _ => None,
        };
        if let Some(cls) = prio_class {
            unsafe {
                let h = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
                if !h.is_null() {
                    if SetPriorityClass(h, cls) != 0 {
                        applied_any = true;
                        logger::info("BOOST", format!("prioridade aplicada pid={pid} nivel={}", cfg.cpu_priority));
                    }
                    CloseHandle(h);
                }
            }
        }

        let timer_1ms = if cfg.timer_resolution == "1ms" {
            let ok = unsafe { timeBeginPeriod(1) } == 0;
            if ok {
                applied_any = true;
                logger::info("BOOST", format!("timer 1ms ativado para {game_id}"));
            }
            ok
        } else {
            false
        };

        let prev_power_guid = if cfg.power_boost == "high_perf" {
            let prev = crate::tweaks::enter_game_power_boost();
            if prev.is_some() {
                applied_any = true;
                logger::info("BOOST", format!("plano de energia elevado para {game_id}"));
            }
            prev
        } else {
            None
        };

        if applied_any || timer_1ms || prev_power_guid.is_some() {
            Some(Self { timer_1ms, prev_power_guid })
        } else {
            None
        }
    }
}

impl Drop for ActiveGameBoost {
    fn drop(&mut self) {
        if self.timer_1ms {
            unsafe {
                timeEndPeriod(1);
            }
        }
        if let Some(ref guid) = self.prev_power_guid {
            crate::tweaks::restore_power_scheme(guid);
        }
    }
}

const RELAY_FLAG: &str = "--capture-relay";
const STANDBY_RELAY_FLAG: &str = "--standby-relay";
const GRANT_ETW_FLAG: &str = "--grant-etw-access";

#[derive(Debug, Clone, PartialEq, Eq)]
struct StandbyRelayArgs {
    dir: PathBuf,
    parent_pid: u32,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
struct RelayCommand {
    seq: u64,
    action: String,
    #[serde(default)]
    pid: u32,
    #[serde(default)]
    csv: String,
}

fn build_standby_relay_cli_args(dir: &std::path::Path, parent_pid: u32) -> Vec<String> {
    vec![
        STANDBY_RELAY_FLAG.into(),
        "--dir".into(),
        dir.to_string_lossy().into_owned(),
        "--parent".into(),
        parent_pid.to_string(),
    ]
}

fn parse_standby_relay_cli_args<I, S>(iter: I) -> Option<StandbyRelayArgs>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw: Vec<String> = iter.into_iter().map(|s| s.as_ref().to_string()).collect();
    if !raw.iter().any(|a| a == STANDBY_RELAY_FLAG) {
        return None;
    }
    let mut dir: Option<PathBuf> = None;
    let mut parent_pid: Option<u32> = None;
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--dir" if i + 1 < raw.len() => {
                dir = Some(PathBuf::from(&raw[i + 1]));
                i += 2;
            }
            "--parent" if i + 1 < raw.len() => {
                parent_pid = raw[i + 1].parse::<u32>().ok();
                i += 2;
            }
            _ => i += 1,
        }
    }
    Some(StandbyRelayArgs {
        dir: dir?,
        parent_pid: parent_pid?,
    })
}

#[repr(C)]
struct SidIdentifierAuthority {
    value: [u8; 6],
}

#[repr(C)]
struct TokenUserBuf {
    sid: *mut std::ffi::c_void,
    attributes: u32,
}

#[repr(C)]
struct LocalGroupMembersInfo0 {
    sid: *mut std::ffi::c_void,
}

const SECURITY_BUILTIN_DOMAIN_RID: u32 = 32;
const DOMAIN_ALIAS_RID_LOGGING_USERS: u32 = 559; // S-1-5-32-559 (Performance Log Users)
const TOKEN_QUERY_ACCESS: u32 = 0x0008;
const TOKEN_USER_INFO_CLASS: u32 = 1;
const PROCESS_QUERY_LIMITED_INFO: u32 = 0x1000;
const ERROR_MEMBER_IN_ALIAS: u32 = 1378;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn AllocateAndInitializeSid(
        auth: *const SidIdentifierAuthority,
        sub_auth_count: u8,
        sub0: u32,
        sub1: u32,
        sub2: u32,
        sub3: u32,
        sub4: u32,
        sub5: u32,
        sub6: u32,
        sub7: u32,
        sid: *mut *mut std::ffi::c_void,
    ) -> i32;
    fn FreeSid(sid: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    fn CheckTokenMembership(
        token_handle: *mut std::ffi::c_void,
        sid_to_check: *mut std::ffi::c_void,
        is_member: *mut i32,
    ) -> i32;
    fn LookupAccountSidW(
        system_name: *const u16,
        sid: *mut std::ffi::c_void,
        name: *mut u16,
        cch_name: *mut u32,
        referenced_domain: *mut u16,
        cch_domain: *mut u32,
        pe_use: *mut u32,
    ) -> i32;
    fn OpenProcessToken(
        process_handle: *mut std::ffi::c_void,
        desired_access: u32,
        token_handle: *mut *mut std::ffi::c_void,
    ) -> i32;
    fn GetTokenInformation(
        token_handle: *mut std::ffi::c_void,
        token_information_class: u32,
        token_information: *mut std::ffi::c_void,
        token_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
    fn GetLengthSid(sid: *mut std::ffi::c_void) -> u32;
}

#[link(name = "netapi32")]
unsafe extern "system" {
    fn NetLocalGroupAddMembers(
        servername: *const u16,
        groupname: *const u16,
        level: u32,
        buf: *const std::ffi::c_void,
        totalentries: u32,
    ) -> u32;
}

/// Verifica (com cache em memória) se o token do processo atual pertence ao grupo oficial do Windows
/// `Performance Log Users` (`S-1-5-32-559`), que permite rodar o Intel PresentMon/ETW sem UAC.
pub fn in_perf_log_users() -> bool {
    static CACHED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHED.get_or_init(|| unsafe {
        let auth = SidIdentifierAuthority {
            value: [0, 0, 0, 0, 0, 5],
        };
        let mut sid: *mut std::ffi::c_void = std::ptr::null_mut();
        if AllocateAndInitializeSid(
            &auth,
            2,
            SECURITY_BUILTIN_DOMAIN_RID,
            DOMAIN_ALIAS_RID_LOGGING_USERS,
            0,
            0,
            0,
            0,
            0,
            0,
            &mut sid,
        ) == 0
            || sid.is_null()
        {
            return false;
        }
        let mut is_member: i32 = 0;
        let ok = CheckTokenMembership(std::ptr::null_mut(), sid, &mut is_member) != 0 && is_member != 0;
        FreeSid(sid);
        ok
    })
}

/// True quando este processo pode abrir sessões ETW do PresentMon diretamente sem solicitar UAC.
pub fn can_trace_etw() -> bool {
    elevated() || in_perf_log_users()
}

fn read_process_user_sid(proc_handle: *mut std::ffi::c_void) -> Option<Vec<u8>> {
    unsafe {
        let mut tok: *mut std::ffi::c_void = std::ptr::null_mut();
        if OpenProcessToken(proc_handle, TOKEN_QUERY_ACCESS, &mut tok) == 0 || tok.is_null() {
            return None;
        }
        let mut needed: u32 = 0;
        GetTokenInformation(tok, TOKEN_USER_INFO_CLASS, std::ptr::null_mut(), 0, &mut needed);
        if needed == 0 || needed > 4096 {
            CloseHandle(tok);
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        let ok = GetTokenInformation(
            tok,
            TOKEN_USER_INFO_CLASS,
            buf.as_mut_ptr() as *mut std::ffi::c_void,
            needed,
            &mut needed,
        );
        CloseHandle(tok);
        if ok == 0 {
            return None;
        }
        let tu = &*(buf.as_ptr() as *const TokenUserBuf);
        if tu.sid.is_null() {
            return None;
        }
        let sid_len = GetLengthSid(tu.sid) as usize;
        if sid_len == 0 || sid_len > 256 {
            return None;
        }
        Some(std::slice::from_raw_parts(tu.sid as *const u8, sid_len).to_vec())
    }
}

/// Concede permissão nativa ETW (uma única vez) adicionando o usuário atual (e o dono do `explorer.exe`
/// quando elevado por outra conta) ao grupo local `Performance Log Users` (`S-1-5-32-559`) via Win32.
/// Zero PowerShell, zero `net.exe`, zero `schtasks`.
pub fn grant_current_user_etw_access() -> Result<bool, String> {
    unsafe {
        let auth = SidIdentifierAuthority {
            value: [0, 0, 0, 0, 0, 5],
        };
        let mut group_sid: *mut std::ffi::c_void = std::ptr::null_mut();
        if AllocateAndInitializeSid(
            &auth,
            2,
            SECURITY_BUILTIN_DOMAIN_RID,
            DOMAIN_ALIAS_RID_LOGGING_USERS,
            0,
            0,
            0,
            0,
            0,
            0,
            &mut group_sid,
        ) == 0
            || group_sid.is_null()
        {
            return Err("Falha ao construir SID S-1-5-32-559".into());
        }

        let mut name_buf = vec![0u16; 256];
        let mut name_len = name_buf.len() as u32;
        let mut dom_buf = vec![0u16; 256];
        let mut dom_len = dom_buf.len() as u32;
        let mut pe_use: u32 = 0;
        let resolved = LookupAccountSidW(
            std::ptr::null(),
            group_sid,
            name_buf.as_mut_ptr(),
            &mut name_len,
            dom_buf.as_mut_ptr(),
            &mut dom_len,
            &mut pe_use,
        );
        FreeSid(group_sid);
        if resolved == 0 || name_len == 0 {
            return Err("Falha ao resolver nome do grupo Performance Log Users".into());
        }
        name_buf.truncate(name_len as usize);
        name_buf.push(0);

        // Coleta o SID do usuário atual e também do dono do `explorer.exe` (caso UAC tenha usado outra conta admin)
        let mut target_sids: Vec<Vec<u8>> = Vec::new();
        if let Some(sid) = read_process_user_sid(GetCurrentProcess()) {
            target_sids.push(sid);
        }
        if let Ok(mut sys) = System::new() {
            sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
            for (pid, p) in sys.processes() {
                if p.name().to_string_lossy().eq_ignore_ascii_case("explorer.exe") {
                    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFO, 0, pid.as_u32());
                    if !h.is_null() {
                        if let Some(esid) = read_process_user_sid(h) {
                            if !target_sids.iter().any(|s| s == &esid) {
                                target_sids.push(esid);
                            }
                        }
                        CloseHandle(h);
                    }
                    break;
                }
            }
        }
        if target_sids.is_empty() {
            return Err("Não foi possível identificar o SID do usuário".into());
        }

        let mut any_ok = false;
        let mut last_err = 0u32;
        for mut sid_bytes in target_sids {
            let member = LocalGroupMembersInfo0 {
                sid: sid_bytes.as_mut_ptr() as *mut std::ffi::c_void,
            };
            let rc = NetLocalGroupAddMembers(
                std::ptr::null(),
                name_buf.as_ptr(),
                0,
                &member as *const LocalGroupMembersInfo0 as *const std::ffi::c_void,
                1,
            );
            if rc == 0 || rc == ERROR_MEMBER_IN_ALIAS {
                any_ok = true;
            } else {
                last_err = rc;
            }
        }
        if any_ok {
            Ok(true)
        } else {
            Err(format!("NetLocalGroupAddMembers retornou código {last_err}"))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RelayArgs {
    pid: u32,
    csv: PathBuf,
    stop_file: PathBuf,
    done_file: PathBuf,
}

#[cfg(test)]
fn build_relay_cli_args(
    pid: u32,
    csv: &std::path::Path,
    stop_file: &std::path::Path,
    done_file: &std::path::Path,
) -> Vec<String> {
    vec![
        RELAY_FLAG.into(),
        "--pid".into(),
        pid.to_string(),
        "--csv".into(),
        csv.to_string_lossy().into_owned(),
        "--stop".into(),
        stop_file.to_string_lossy().into_owned(),
        "--done".into(),
        done_file.to_string_lossy().into_owned(),
    ]
}

fn parse_relay_cli_args<I, S>(iter: I) -> Option<RelayArgs>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw: Vec<String> = iter.into_iter().map(|s| s.as_ref().to_string()).collect();
    if !raw.iter().any(|a| a == RELAY_FLAG) {
        return None;
    }
    let mut pid: Option<u32> = None;
    let mut csv: Option<PathBuf> = None;
    let mut stop_file: Option<PathBuf> = None;
    let mut done_file: Option<PathBuf> = None;
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--pid" if i + 1 < raw.len() => {
                pid = raw[i + 1].parse::<u32>().ok();
                i += 2;
            }
            "--csv" if i + 1 < raw.len() => {
                csv = Some(PathBuf::from(&raw[i + 1]));
                i += 2;
            }
            "--stop" if i + 1 < raw.len() => {
                stop_file = Some(PathBuf::from(&raw[i + 1]));
                i += 2;
            }
            "--done" if i + 1 < raw.len() => {
                done_file = Some(PathBuf::from(&raw[i + 1]));
                i += 2;
            }
            _ => i += 1,
        }
    }
    Some(RelayArgs {
        pid: pid?,
        csv: csv?,
        stop_file: stop_file?,
        done_file: done_file?,
    })
}

/// Modos auxiliares nativos sem janela:
/// - `--grant-etw-access`: adiciona o usuário ao grupo `Performance Log Users` (`S-1-5-32-559`) durante o instalador.
/// - `--standby-relay`: helper elevado único reutilizado por toda a sessão do VONRYX (pede UAC no máximo 1 vez).
/// - `--capture-relay`: modo legado de captura avulsa.
pub fn try_run_relay_from_args() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == GRANT_ETW_FLAG) {
        match grant_current_user_etw_access() {
            Ok(_) => logger::info("ETW", "permissao Performance Log Users garantida para o usuario"),
            Err(e) => logger::warn("ETW", format!("nao foi possivel conceder Performance Log Users: {e}")),
        }
        return true;
    }
    if let Some(cfg) = parse_standby_relay_cli_args(&args) {
        run_standby_relay_worker(cfg);
        return true;
    }
    if let Some(cfg) = parse_relay_cli_args(&args) {
        run_relay_worker(cfg);
        return true;
    }
    false
}

fn run_standby_relay_worker(cfg: StandbyRelayArgs) {
    // Aproveita a elevação única da sessão para conceder Performance Log Users permanentemente (próximo login = 0 UAC)
    if let Err(e) = grant_current_user_etw_access() {
        logger::warn("RELAY", format!("grant_current_user_etw_access: {e}"));
    }
    let _ = std::fs::create_dir_all(&cfg.dir);
    let pm = presentmon_path();
    let mut daemon = match PmDaemon::start(&pm) {
        Ok(d) => d,
        Err(e) => {
            let _ = std::fs::write(cfg.dir.join("failed"), e);
            return;
        }
    };
    let _ = std::fs::write(cfg.dir.join("ready"), std::process::id().to_string());

    let cmd_path = cfg.dir.join("cmd.json");
    let mut last_seq = 0u64;

    loop {
        std::thread::sleep(Duration::from_millis(80));
        if !is_pid_alive_fast(cfg.parent_pid) {
            break;
        }
        if let Some((_st, _err)) = daemon.poll_exited() {
            // Tenta rearmar o PresentMon standby caso o processo tenha caído
            if let Ok(restarted) = PmDaemon::start(&pm) {
                daemon = restarted;
            } else {
                break;
            }
        }
        let Ok(raw) = std::fs::read_to_string(&cmd_path) else {
            continue;
        };
        let Ok(cmd) = serde_json::from_str::<RelayCommand>(&raw) else {
            continue;
        };
        if cmd.seq <= last_seq {
            continue;
        }
        last_seq = cmd.seq;
        match cmd.action.as_str() {
            "attach" => {
                if cmd.pid > 0 && !cmd.csv.is_empty() {
                    let tr = Arc::new(Mutex::new(LiveTracker::default()));
                    daemon.attach(cmd.pid, std::path::Path::new(&cmd.csv), tr);
                }
                let _ = std::fs::write(cfg.dir.join(format!("ack_{}", cmd.seq)), b"ok");
            }
            "detach" => {
                let _ = daemon.detach();
                let _ = std::fs::write(cfg.dir.join(format!("ack_{}", cmd.seq)), b"ok");
            }
            "shutdown" => {
                let _ = daemon.detach();
                let _ = std::fs::write(cfg.dir.join(format!("ack_{}", cmd.seq)), b"ok");
                break;
            }
            _ => {}
        }
    }
    daemon.stop(&pm);
}

fn run_relay_worker(cfg: RelayArgs) {
    let pm = presentmon_path();
    let args = [
        "--process_id".to_string(),
        cfg.pid.to_string(),
        "--output_stdout".into(),
        "--session_name".into(),
        SESSION_NAME.into(),
        "--stop_existing_session".into(),
        "--no_console_stats".into(),
        "--no_track_input".into(),
        "--set_circular_buffer_size".into(),
        "32768".into(),
        "--v2_metrics".into(),
    ];

    let mut child = match Command::new(&pm)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::write(&cfg.done_file, format!("start_failed|{e}"));
            return;
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let err_buf = Arc::new(Mutex::new(String::new()));
    let err_bg = err_buf.clone();
    let err_thread = std::thread::spawn(move || {
        let Some(err) = stderr else { return };
        let mut lines = Vec::new();
        for line in BufReader::new(err).lines().map_while(Result::ok) {
            let t = line.trim();
            if !t.is_empty() {
                lines.push(t.to_string());
                if lines.len() >= 6 {
                    break;
                }
            }
        }
        if let Ok(mut g) = err_bg.lock() {
            *g = lines.join(" ");
        }
    });

    let finished = Arc::new(AtomicBool::new(false));
    let finished_w = finished.clone();
    let stop_w = cfg.stop_file.clone();
    let pm_w = pm.clone();
    let target_pid = cfg.pid;
    let watcher = std::thread::spawn(move || {
        while !finished_w.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(400));
            let should_stop = stop_w.exists() || !is_pid_alive_fast(target_pid);
            if should_stop {
                let _ = Command::new(&pm_w)
                    .args(["--terminate_existing_session", "--session_name", SESSION_NAME])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .creation_flags(CREATE_NO_WINDOW)
                    .status();
                break;
            }
        }
    });

    let mut lines_written = 0usize;
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .share_mode(FILE_SHARE_ALL)
        .open(&cfg.csv)
        .ok();
    let mut writer = file.map(BufWriter::new);
    let mut last_flush = Instant::now();

    if let Some(out) = stdout {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(w) = writer.as_mut() {
                let _ = writeln!(w, "{line}");
                lines_written += 1;
                if lines_written == 1 || last_flush.elapsed() >= Duration::from_millis(250) {
                    let _ = w.flush();
                    last_flush = Instant::now();
                }
            }
        }
    }

    if let Some(mut w) = writer {
        let _ = w.flush();
    }
    finished.store(true, Ordering::Release);

    let deadline = Instant::now() + Duration::from_millis(1200);
    while Instant::now() < deadline {
        if child.try_wait().ok().flatten().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
    }
    let exit_code = child
        .wait()
        .ok()
        .and_then(|s| s.code())
        .unwrap_or(-1);

    let _ = watcher.join();
    let _ = err_thread.join();

    let done_msg = if lines_written > 0 {
        "ok".to_string()
    } else {
        let err_text = err_buf.lock().map(|g| g.clone()).unwrap_or_default();
        format!("exit={exit_code}|{err_text}")
    };
    let _ = std::fs::write(&cfg.done_file, done_msg);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LaunchMode {
    /// "Jogar e medir": força medição deste jogo ao abrir (mesmo com auto_monitor desligado)
    Measure,
    /// "Jogar" (sem medir): ignora este jogo no monitor automático até ele fechar
    NoMeasure,
}

struct LaunchIntent {
    game_id: String,
    mode: LaunchMode,
    at: Instant,
    seen_pid: Option<u32>,
    /// Reabre a janela principal quando o jogo/monitoramento encerrar (comportamento estilo EA App).
    restore_on_exit: bool,
}

struct RelayClient {
    ctrl_dir: PathBuf,
    relay_pid: u32,
    seq: u64,
}

impl RelayClient {
    fn alive(&self) -> bool {
        is_pid_alive_fast(self.relay_pid)
    }

    fn send_cmd(&mut self, action: &str, pid: u32, csv: &str, wait_ack_ms: u64) -> Result<(), String> {
        self.seq += 1;
        let seq = self.seq;
        let cmd = RelayCommand {
            seq,
            action: action.into(),
            pid,
            csv: csv.into(),
        };
        let body = serde_json::to_string(&cmd).map_err(|e| e.to_string())?;
        let tmp = self.ctrl_dir.join("cmd.tmp");
        let dst = self.ctrl_dir.join("cmd.json");
        std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &dst).map_err(|e| e.to_string())?;
        if wait_ack_ms > 0 {
            let ack = self.ctrl_dir.join(format!("ack_{seq}"));
            let deadline = Instant::now() + Duration::from_millis(wait_ack_ms);
            while Instant::now() < deadline {
                if ack.exists() {
                    let _ = std::fs::remove_file(&ack);
                    break;
                }
                if !self.alive() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Capture {
    active: Option<Active>,
    /// Sessão standby do PresentMon (quando elevado ou em Performance Log Users)
    daemon: Option<PmDaemon>,
    /// Helper standby elevado reutilizado na 1ª sessão antes do reinício (pede UAC no máximo 1 vez)
    relay: Option<RelayClient>,
    last_daemon_attempt: Option<Instant>,
    last_error: String,
    /// Jogos ignorados até fecharem (usuário parou a captura manualmente ou escolheu "Jogar" sem medir)
    skip_pid: Option<u32>,
    /// Intenção explícita do usuário ao clicar em "Jogar" ou "Jogar e medir"
    launch_intent: Option<LaunchIntent>,
    /// Pausa o monitor em segundo plano durante encerramento/atualização (evita rearmar PresentMon enquanto NSIS grava)
    shutting_down: bool,
}

pub type Shared = Arc<Mutex<Capture>>;

fn presentmon_path() -> PathBuf {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_default();
    let beside = dir.join("presentmon.exe");
    if beside.exists() {
        return beside;
    }
    let triple = dir.join("presentmon-x86_64-pc-windows-msvc.exe");
    if triple.exists() {
        return triple;
    }
    // Fallback em desenvolvimento (src-tauri/binaries)
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("binaries")
        .join("presentmon-x86_64-pc-windows-msvc.exe");
    if dev.exists() {
        return dev;
    }
    beside
}

pub fn elevated() -> bool {
    is_elevated::is_elevated()
}

impl Capture {
    fn snapshot_inner(&self, consume_tick: bool) -> Option<LiveSnapshot> {
        let a = self.active.as_ref()?;
        let sys = a.sampler.as_ref().and_then(|s| s.latest());
        if let Some(tr) = &a.live_tracker {
            let mut g = tr.lock().unwrap();
            let (total_frames, fps, low1_fps, low01_fps, frametime_ms, pm_gpu_pct, stutters, stutter_ms, history_ms) =
                if consume_tick { g.take_tick() } else { g.peek() };
            let runtime = g.runtime();
            Some(LiveSnapshot {
                pid: a.pid,
                game_name: a.game.name.clone(),
                csv: a.csv.clone(),
                elapsed_s: a.started.elapsed().as_secs(),
                fallback_active: a.fallback_active,
                streamed: true,
                total_frames,
                fps,
                low1_fps,
                low01_fps,
                frametime_ms,
                pm_gpu_pct,
                stutters,
                stutter_ms,
                history_ms,
                runtime,
                sys,
            })
        } else {
            Some(LiveSnapshot {
                pid: a.pid,
                game_name: a.game.name.clone(),
                csv: a.csv.clone(),
                elapsed_s: a.started.elapsed().as_secs(),
                fallback_active: a.fallback_active,
                streamed: false,
                total_frames: 0,
                fps: 0.0,
                low1_fps: 0.0,
                low01_fps: 0.0,
                frametime_ms: 0.0,
                pm_gpu_pct: None,
                stutters: 0,
                stutter_ms: None,
                history_ms: Vec::new(),
                runtime: None,
                sys,
            })
        }
    }

    pub fn live_snapshot(&self) -> Option<LiveSnapshot> {
        self.snapshot_inner(true)
    }

    pub fn peek_live_snapshot(&self) -> Option<LiveSnapshot> {
        self.snapshot_inner(false)
    }

    fn relay_alive(&self) -> bool {
        self.relay.as_ref().is_some_and(|r| r.alive())
    }

    pub fn status(&self) -> CaptureStatus {
        let ready = can_trace_etw() || self.relay_alive();
        match &self.active {
            Some(a) => CaptureStatus {
                active: true,
                game_name: a.game.name.clone(),
                exe: a.exe.clone(),
                pid: a.pid,
                elapsed_s: a.started.elapsed().as_secs(),
                elevated: ready,
                last_error: self.last_error.clone(),
                fallback_active: a.fallback_active,
                ad_hoc: !a.save_session,
            },
            None => CaptureStatus { elevated: ready, last_error: self.last_error.clone(), ..Default::default() },
        }
    }

    /// Verifica se o daemon standby encerrou inesperadamente, coleta o stderr e limpa a referência.
    /// Retorna `Some((status_str, stderr))` se acabou de encerrar.
    fn reap_dead_daemon(&mut self) -> Option<(String, String)> {
        let exited = self.daemon.as_mut().and_then(|d| d.poll_exited());
        if let Some((status, err)) = exited {
            self.daemon = None;
            logger::warn(
                "CAPTURE",
                format!("PresentMon standby encerrou (status={status}, stderr={err})"),
            );
            let friendly = friendly_pm_error(&err);
            if !friendly.is_empty() {
                self.last_error = friendly;
            }
            return Some((status, err));
        }
        None
    }

    /// Garante que o daemon standby do PresentMon esteja rodando (quando elevado ou em Performance Log Users).
    /// Retorna `Ok(reused)` onde `reused == true` indica que a sessão ETW já estava ativa antes do jogo.
    fn ensure_daemon(&mut self, force: bool) -> Result<bool, String> {
        if !can_trace_etw() {
            return Ok(false);
        }
        let _ = self.reap_dead_daemon();
        if self.daemon.is_some() {
            return Ok(true);
        }
        if !force {
            if let Some(prev) = self.last_daemon_attempt {
                if prev.elapsed() < DAEMON_RETRY_COOLDOWN {
                    return Ok(false);
                }
            }
        }
        let pm = presentmon_path();
        if !pm.exists() {
            return Err(format!("PresentMon não encontrado em {}", pm.display()));
        }
        self.last_daemon_attempt = Some(Instant::now());
        let daemon = PmDaemon::start(&pm)?;
        self.daemon = Some(daemon);
        Ok(false)
    }

    fn start(&mut self, game: Game, exe: String, pid: u32) -> Result<(), String> {
        self.start_inner(game, exe, pid, true, false)
    }

    fn start_with_restore(&mut self, game: Game, exe: String, pid: u32, restore_on_exit: bool) -> Result<(), String> {
        self.start_inner(game, exe, pid, true, restore_on_exit)
    }

    /// Garante o helper standby elevado da sessão (pede UAC apenas 1 única vez enquanto o usuário ainda não reiniciou após o grant ETW).
    fn ensure_standby_relay(&mut self) -> Result<bool, String> {
        if let Some(ref r) = self.relay {
            if r.alive() {
                return Ok(true);
            }
            let _ = std::fs::remove_dir_all(&r.ctrl_dir);
            self.relay = None;
        }
        let self_exe = std::env::current_exe()
            .map_err(|e| format!("Falha ao localizar executável do VONRYX: {e}"))?;
        let ctrl_dir = store::dir("captures").join(format!("relay_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ctrl_dir);
        std::fs::create_dir_all(&ctrl_dir).map_err(|e| e.to_string())?;
        let args = build_standby_relay_cli_args(&ctrl_dir, std::process::id());
        crate::win_elevate::run_elevated(&self_exe, &args, false)?;

        let ready_p = ctrl_dir.join("ready");
        let failed_p = ctrl_dir.join("failed");
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(txt) = std::fs::read_to_string(&ready_p) {
                if let Ok(rpid) = txt.trim().parse::<u32>() {
                    self.relay = Some(RelayClient {
                        ctrl_dir,
                        relay_pid: rpid,
                        seq: 0,
                    });
                    logger::info("CAPTURE", format!("standby relay elevado pronto pid={rpid}"));
                    return Ok(false);
                }
            }
            if let Ok(err) = std::fs::read_to_string(&failed_p) {
                let _ = std::fs::remove_dir_all(&ctrl_dir);
                return Err(format!("Falha ao iniciar telemetria: {}", err.trim()));
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        let _ = std::fs::remove_dir_all(&ctrl_dir);
        Err("Tempo esgotado aguardando o helper de telemetria".into())
    }

    fn start_inner(&mut self, game: Game, exe: String, pid: u32, save_session: bool, restore_on_exit: bool) -> Result<(), String> {
        if self.active.is_some() {
            return Err("Já existe uma captura em andamento".into());
        }
        let pm = presentmon_path();
        if !pm.exists() {
            return Err(format!("PresentMon não encontrado em {}", pm.display()));
        }
        let csv = store::dir("captures").join(format!("{}_{}.csv", pid, chrono::Local::now().format("%Y%m%d_%H%M%S")));

        let (daemon_attached, relay_attached, live_tracker, stop_file, done_file, uac_declined) = if can_trace_etw() {
            // Zero UAC (elevado ou membro de Performance Log Users): reutiliza sessão ETW standby local
            let reused = self.ensure_daemon(true)?;
            logger::info(
                "CAPTURE",
                format!(
                    "iniciando captura game={} exe={} pid={} etw_direct=true daemon_reused={reused} save_session={save_session}",
                    game.name, exe, pid
                ),
            );
            let tracker = Arc::new(Mutex::new(LiveTracker::default()));
            if let Some(d) = self.daemon.as_ref() {
                d.attach(pid, &csv, tracker.clone());
            }
            (true, false, Some(tracker), None, None, false)
        } else {
            // 1ª sessão antes de reiniciar o Windows após o grant ETW: usa helper standby único na sessão (pede UAC 1 só vez)
            match self.ensure_standby_relay() {
                Ok(reused) => {
                    logger::info(
                        "CAPTURE",
                        format!(
                            "iniciando captura via standby relay game={} exe={} pid={} relay_reused={reused} save_session={save_session}",
                            game.name, exe, pid
                        ),
                    );
                    let csv_str = csv.to_string_lossy().into_owned();
                    let attached = self
                        .relay
                        .as_mut()
                        .and_then(|r| r.send_cmd("attach", pid, &csv_str, 1500).ok())
                        .is_some();
                    (false, attached, None, None, None, !attached)
                }
                Err(e) => {
                    logger::warn("CAPTURE", format!("elevacao UAC recusada ou falhou: {e}"));
                    (false, false, None, None, None, true)
                }
            }
        };
        if uac_declined {
            self.last_error = "Permissão de administrador recusada — medindo apenas GPU/CPU/VRAM".into();
        } else {
            self.last_error.clear();
        }
        let boost = ActiveGameBoost::acquire(&game.id, pid);
        self.active = Some(Active {
            game,
            exe,
            pid,
            csv,
            stop_file,
            done_file,
            daemon_attached,
            relay_attached,
            live_tracker,
            sampler: Some(SysSampler::start()),
            _boost: boost,
            fallback_active: uac_declined,
            save_session,
            restore_on_exit,
            started: Instant::now(),
            started_at: chrono::Local::now().to_rfc3339(),
        });
        Ok(())
    }

    /// Encerra a captura atual, processa o CSV (ou fallback GPU/CPU/VRAM se anti-cheat bloqueou) e salva a sessão.
    fn finish(&mut self) -> Option<Result<Session, String>> {
        self.finish_with_restore().0
    }

    /// Encerra a captura atual e informa também se a janela principal deve reabrir automaticamente.
    fn finish_with_restore(&mut self) -> (Option<Result<Session, String>>, bool) {
        let Some(mut a) = self.active.take() else {
            return (None, false);
        };
        let restore_on_exit = a.restore_on_exit;
        if a.daemon_attached {
            // Modo ETW direto: desconecta e faz flush do CSV mantendo a sessão standby pronta para o próximo jogo
            if let Some(d) = self.daemon.as_ref() {
                let frames = d.detach();
                logger::info(
                    "CAPTURE",
                    format!("sink desconectado pid={} frames_roteados={frames}", a.pid),
                );
            }
            let _ = self.reap_dead_daemon();
        } else if a.relay_attached {
            // Standby relay da sessão: apenas desconecta o CSV mantendo o helper vivo para os próximos jogos (0 UAC!)
            if let Some(r) = self.relay.as_mut() {
                let _ = r.send_cmd("detach", 0, "", 2500);
            }
        } else if let Some(stop_p) = &a.stop_file {
            // Modo não-elevado: sinaliza o helper PowerShell elevado para encerrar o PresentMon e fechar o CSV
            let _ = std::fs::write(stop_p, b"stop");
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline {
                if a.done_file.as_ref().is_some_and(|d| d.exists()) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if let Some(done_p) = &a.done_file {
                if let Ok(msg) = std::fs::read_to_string(done_p) {
                    let trimmed = msg.trim();
                    if !trimmed.is_empty() && trimmed != "ok" {
                        logger::warn("CAPTURE", format!("relay PresentMon encerrou: {trimmed}"));
                    }
                }
            }
        }
        let sys_sum = a.sampler.take().map(|s| s.stop()).unwrap_or_default();
        if !a.save_session {
            let _ = std::fs::remove_file(&a.csv);
            if let Some(p) = &a.stop_file {
                let _ = std::fs::remove_file(p);
            }
            if let Some(p) = &a.done_file {
                let _ = std::fs::remove_file(p);
            }
            return (None, restore_on_exit);
        }
        let result = (|| {
            let pm_res = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_ALL)
                .open(&a.csv)
                .map_err(|_| {
                    if can_trace_etw() || self.relay_alive() {
                        "Nenhum dado capturado".to_string()
                    } else {
                        "Nenhum dado capturado — o PresentMon precisa de permissão de administrador".to_string()
                    }
                })
                .and_then(metrics::from_reader);

            let (metrics_final, mut auto_label) = match pm_res {
                Ok(mut m) if m.frames >= MIN_FRAMES => {
                    // Enriquece sessão normal do PresentMon com CPU % e pico de VRAM reais
                    if m.gpu_busy_pct.is_none() {
                        m.gpu_busy_pct = sys_sum.gpu_avg_pct;
                    }
                    m.cpu_avg_pct = sys_sum.cpu_avg_pct;
                    m.vram_max_gb = sys_sum.vram_max_gb;
                    (m, String::new())
                }
                other => {
                    // Fallback automático para jogos cujo anti-cheat bloqueia frames do PresentMon (ex.: BF6, Delta Force)
                    if sys_sum.samples >= telemetry::MIN_FALLBACK_SAMPLES
                        && sys_sum.duration_s >= telemetry::MIN_FALLBACK_DURATION_S
                    {
                        let fb = sys_sum.into_fallback_metrics()?;
                        (fb, "Modo anti-cheat (GPU/CPU/VRAM)".to_string())
                    } else {
                        match other {
                            Ok(m) => {
                                return Err(format!("Sessão muito curta ({} frames) — descartada", m.frames));
                            }
                            Err(e) => return Err(e),
                        }
                    }
                }
            };

            if auto_label.is_empty() {
                if let Some(after_lbl) = crate::game_optimizer::take_pending_after_label(&a.game.id) {
                    auto_label = after_lbl;
                }
            }

            let s = Session {
                id: format!("{}-{}", chrono::Local::now().format("%Y%m%d%H%M%S"), a.pid),
                game_id: a.game.id.clone(),
                game_name: a.game.name.clone(),
                exe: a.exe.clone(),
                started_at: a.started_at.clone(),
                ended_at: chrono::Local::now().to_rfc3339(),
                label: auto_label,
                metrics: metrics_final,
            };
            store::save_session(&s)?;
            Ok(s)
        })();
        let _ = std::fs::remove_file(&a.csv);
        if let Some(p) = &a.stop_file {
            let _ = std::fs::remove_file(p);
        }
        if let Some(p) = &a.done_file {
            let _ = std::fs::remove_file(p);
        }
        if let Err(e) = &result {
            self.last_error = e.clone();
        }
        (Some(result), restore_on_exit)
    }
}

/// Detecta se um processo Java (`javaw.exe`/`java.exe`) é o jogo Minecraft real (excluindo o SKlauncher).
fn is_minecraft_java_proc(name: &str, exe_low: &str, cmd: &[std::ffi::OsString]) -> bool {
    if name != "javaw.exe" && name != "java.exe" {
        return false;
    }
    if exe_low.contains("sklauncher") {
        return false;
    }
    let mut is_mc = false;
    for arg in cmd {
        let a = arg.to_string_lossy().to_lowercase();
        if a.contains("sklauncher.jar") || a.contains("sklauncher-fx.jar") {
            return false;
        }
        if a.contains("net.minecraft")
            || a.contains("bootstraplauncher")
            || a.contains("net.fabricmc")
            || a.contains(".minecraft\\versions\\")
            || a.contains(".minecraft/versions/")
            || a.contains("minecraft.client")
        {
            is_mc = true;
        }
    }
    is_mc
}

/// Encontra o processo principal de um jogo em execução (correspondência exata do .exe ou maior RAM dentro da pasta).
fn find_running(sys: &System, games: &[Game]) -> Option<(Game, String, u32, u64)> {
    let mut best: Option<(Game, String, u32, u64)> = None;
    for p in sys.processes().values() {
        let Some(exe) = p.exe() else { continue };
        let exe_low = exe.to_string_lossy().to_lowercase();
        let name = p.name().to_string_lossy().to_lowercase();
        let skip_helper = name.contains("crash")
            || name.contains("launcher")
            || name.contains("helper")
            || name.contains("updater")
            || name.ends_with("_be.exe")
            || name == "beservice.exe"
            || matches!(
                name.as_str(),
                "playgtav.exe" | "playrdr2.exe" | "playmaxpayne3.exe" | "playlanoire.exe" | "playbully.exe"
            );
        for g in games {
            if !g.installed {
                continue;
            }
            let matched = if let Some(target_exe) = &g.exe_path {
                if exe_low != target_exe.to_lowercase() {
                    false
                } else if !g.launch_args.is_empty() {
                    // Jogos emulados compartilham o mesmo .exe do emulador (ex.: pcsx2-qt.exe, rpcs3.exe):
                    // confere se a linha de comando do processo contém o caminho da ROM/ISO/EBOOT deste jogo.
                    let rom_arg = g
                        .launch_args
                        .iter()
                        .rev()
                        .find(|a| !a.starts_with('-'))
                        .map(|a| a.to_lowercase());
                    if let Some(needle) = rom_arg {
                        let cmd_joined = p
                            .cmd()
                            .iter()
                            .map(|a| a.to_string_lossy().to_lowercase())
                            .collect::<Vec<_>>()
                            .join(" ");
                        let rom_file = std::path::Path::new(&needle)
                            .file_name()
                            .map(|s| s.to_string_lossy().to_lowercase())
                            .unwrap_or_else(|| needle.clone());
                        cmd_joined.contains(&needle) || (!rom_file.is_empty() && cmd_joined.contains(&rom_file))
                    } else {
                        true
                    }
                } else {
                    true
                }
            } else {
                if skip_helper {
                    continue;
                }
                let dir = g.install_dir.to_lowercase();
                let dir = dir.trim_end_matches('\\');
                let in_dir = dir.len() > 3 && exe_low.starts_with(&format!("{dir}\\"));
                if in_dir {
                    // Em .minecraft\, ignora sklauncher-fx.jar se rodar pelo Java interno
                    !(g.id.starts_with("minecraft:")
                        && p.cmd()
                            .iter()
                            .any(|a| a.to_string_lossy().to_lowercase().contains("sklauncher")))
                } else if g.id.starts_with("minecraft:") {
                    is_minecraft_java_proc(&name, &exe_low, p.cmd())
                } else {
                    false
                }
            };
            if matched {
                let mem = p.memory();
                if best.as_ref().is_none_or(|b| mem > b.3) {
                    best = Some((g.clone(), p.name().to_string_lossy().into(), p.pid().as_u32(), mem));
                }
            }
        }
    }
    best
}

/// Inicia captura manual de um jogo já em execução.
pub fn start_manual(cap: &Shared, games: &[Game], game_id: &str) -> Result<(), String> {
    let mut sys = System::new().map_err(|e| format!("Falha ao consultar processos: {e}"))?;
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_memory(),
    );
    let game: Vec<Game> = games.iter().filter(|g| g.id == game_id).cloned().collect();
    let (g, exe, pid, _) = find_running(&sys, &game).ok_or("O jogo não está em execução — abra o jogo primeiro")?;
    let mut c = cap.lock().unwrap();
    c.skip_pid = None;
    c.start(g, exe, pid)
}

pub fn stop_manual(cap: &Shared) -> Option<Result<Session, String>> {
    let mut c = cap.lock().unwrap();
    c.skip_pid = c.active.as_ref().map(|a| a.pid);
    c.finish()
}

/// Limpa nome amigável para captura avulsa via atalho (ex.: `VALORANT-Win64-Shipping.exe` -> `VALORANT`).
fn clean_adhoc_name(window_title: Option<&str>, exe_name: &str) -> String {
    if let Some(t) = window_title {
        let trimmed = t.trim();
        if !trimmed.is_empty() && trimmed.chars().count() <= 60 {
            return trimmed.to_string();
        }
    }
    let stem = exe_name
        .strip_suffix(".exe")
        .or_else(|| exe_name.strip_suffix(".EXE"))
        .unwrap_or(exe_name);
    for suffix in ["-Win64-Shipping", "-Win32-Shipping", "_Win64_Shipping", "-Shipping"] {
        if let Some(pos) = stem.to_lowercase().find(&suffix.to_lowercase()) {
            let clean = stem[..pos].trim_end_matches(['-', '_', ' ']);
            if !clean.is_empty() {
                return clean.to_string();
            }
        }
    }
    stem.to_string()
}

/// Encontra o jogo da biblioteca correspondente a um caminho de executável (match exato primeiro, depois pasta).
fn match_game_by_exe(games: &[Game], exe_low: &str) -> Option<Game> {
    if let Some(g) = games.iter().find(|g| {
        g.exe_path
            .as_ref()
            .is_some_and(|p| exe_low == p.to_lowercase())
    }) {
        return Some(g.clone());
    }
    games
        .iter()
        .find(|g| {
            if !g.installed {
                return false;
            }
            let dir = g.install_dir.to_lowercase();
            let dir = dir.trim_end_matches('\\');
            dir.len() > 3 && exe_low.starts_with(&format!("{dir}\\"))
        })
        .cloned()
}

/// Inicia captura diretamente no processo em primeiro plano quando o usuário ativa o overlay pelo atalho (`Alt+Shift+O`).
/// - Se o processo pertencer a um jogo da biblioteca, grava sessão completa normalmente.
/// - Caso contrário (ex.: jogo fora da biblioteca), inicia captura ao vivo avulsa sem poluir o histórico de sessões.
pub fn start_for_foreground(
    cap: &Shared,
    games: &[Game],
    fg_pid: u32,
    window_title: Option<String>,
) -> Result<CaptureStatus, String> {
    if fg_pid == 0 {
        return Err("Nenhum processo em foco".into());
    }
    {
        let c = cap.lock().unwrap();
        if c.active.is_some() {
            return Ok(c.status());
        }
    }

    let mut sys = System::new().map_err(|e| format!("Falha ao consultar processo em foco: {e}"))?;
    let target_pid = Pid::from_u32(fg_pid);
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[target_pid]),
        true,
        ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet),
    );
    let proc_info = sys
        .process(target_pid)
        .ok_or_else(|| format!("Processo {fg_pid} não encontrado"))?;
    let exe_name = proc_info.name().to_string_lossy().to_string();
    let exe_path = proc_info.exe().map(|p| p.to_string_lossy().to_string());

    let matched = exe_path
        .as_deref()
        .and_then(|p| {
            let p_low = p.to_lowercase();
            match_game_by_exe(games, &p_low).or_else(|| {
                is_minecraft_java_proc(&exe_name.to_lowercase(), &p_low, proc_info.cmd())
                    .then(|| games.iter().find(|g| g.id.starts_with("minecraft:")).cloned())
                    .flatten()
            })
        });

    let (game, save_session) = if let Some(g) = matched {
        (g, true)
    } else {
        let name = clean_adhoc_name(window_title.as_deref(), &exe_name);
        let install_dir = exe_path
            .as_deref()
            .and_then(|p| std::path::Path::new(p).parent())
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        (
            Game {
                id: format!("adhoc:{fg_pid}"),
                name,
                launcher: "Atalho".into(),
                install_dir,
                installed: true,
                cover_url: None,
                hero_url: None,
                square_url: None,
                exe_path,
                launch_args: Vec::new(),
                custom: false,
                genres: Vec::new(),
                developer: None,
                release_year: None,
                playtime_mins: 0,
            },
            false,
        )
    };

    let mut c = cap.lock().unwrap();
    if c.active.is_some() {
        return Ok(c.status());
    }
    let mut restore_on_exit = false;
    if save_session {
        c.skip_pid = None;
        if c.launch_intent
            .as_ref()
            .is_some_and(|i| i.game_id == game.id)
        {
            restore_on_exit = c.launch_intent.take().is_some_and(|i| i.restore_on_exit);
        } else {
            c.launch_intent = None;
        }
    }
    c.start_inner(game, exe_name, fg_pid, save_session, restore_on_exit)?;
    Ok(c.status())
}

/// Encerra a captura ativa somente se ela for uma captura avulsa iniciada pelo atalho.
pub fn stop_if_ad_hoc(cap: &Shared) -> Option<CaptureStatus> {
    let mut c = cap.lock().unwrap();
    if c.active.as_ref().is_some_and(|a| !a.save_session) {
        let _ = c.finish();
        return Some(c.status());
    }
    None
}

/// Se o jogo especificado já estiver aberto, inicia a captura imediatamente e retorna `Ok(true)`.
pub fn start_if_running(cap: &Shared, game: &Game) -> Result<bool, String> {
    let mut sys = System::new().map_err(|e| format!("Falha ao consultar processos: {e}"))?;
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_memory(),
    );
    let list = [game.clone()];
    let Some((g, exe, pid, _)) = find_running(&sys, &list) else {
        return Ok(false);
    };
    let mut c = cap.lock().unwrap();
    c.skip_pid = None;
    c.launch_intent = None;
    c.start_with_restore(g, exe, pid, true)?;
    Ok(true)
}

/// Registra se o jogo recém-iniciado pelo VONRYX deve ser medido (`measure = true`) ou aberto sem medição (`false`).
pub fn note_launched(cap: &Shared, game_id: &str, measure: bool) {
    let mut c = cap.lock().unwrap();
    if measure {
        c.skip_pid = None;
    }
    c.launch_intent = Some(LaunchIntent {
        game_id: game_id.to_string(),
        mode: if measure {
            LaunchMode::Measure
        } else {
            LaunchMode::NoMeasure
        },
        at: Instant::now(),
        seen_pid: None,
        restore_on_exit: true,
    });
}

/// Encerra qualquer captura ativa e a sessão standby do PresentMon ao sair ou atualizar o aplicativo.
pub fn shutdown(cap: &Shared) {
    let _ = stop_and_shutdown(cap);
}

/// Para o monitoramento com segurança (salvando a sessão em andamento), desliga o PresentMon standby
/// e pausa o loop de monitor até o processo reiniciar — ideal antes de aplicar uma atualização.
pub fn stop_and_shutdown(cap: &Shared) -> (Option<Result<Session, String>>, CaptureStatus) {
    let mut c = cap.lock().unwrap();
    c.shutting_down = true;
    if let Some(pid) = c.active.as_ref().map(|a| a.pid) {
        c.skip_pid = Some(pid);
    }
    let session = if c.active.is_some() { c.finish() } else { None };
    if let Some(daemon) = c.daemon.take() {
        let pm = presentmon_path();
        daemon.stop(&pm);
    }
    if let Some(mut relay) = c.relay.take() {
        let _ = relay.send_cmd("shutdown", 0, "", 1500);
        let _ = std::fs::remove_dir_all(&relay.ctrl_dir);
    }
    let st = c.status();
    (session, st)
}

/// Retoma o monitor em segundo plano caso uma tentativa de atualização seja cancelada ou falhe.
pub fn resume_monitor(cap: &Shared) {
    let mut c = cap.lock().unwrap();
    c.shutting_down = false;
}

/// Loop leve em segundo plano: mantém a sessão ETW standby pronta (quando elevado) e a cada 3 s verifica jogos.
pub fn spawn_monitor<F, G, R>(
    cap: Shared,
    games: Arc<Mutex<Vec<Game>>>,
    on_change: F,
    on_session: G,
    on_restore: R,
)
where
    F: Fn(CaptureStatus) + Send + 'static,
    G: Fn(Result<Session, String>) + Send + 'static,
    R: Fn() + Send + 'static,
{
    std::thread::spawn(move || {
        // Inicia a sessão ETW standby imediatamente ao abrir o VONRYX (elevado ou em Performance Log Users)
        if can_trace_etw() {
            if let Err(e) = cap.lock().unwrap().ensure_daemon(true) {
                logger::warn("CAPTURE", format!("não foi possível iniciar PresentMon standby no boot: {e}"));
            }
        }
        let Ok(mut sys) = System::new() else {
            return;
        };
        let kind = ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_memory();
        loop {
            std::thread::sleep(Duration::from_secs(3));
            let (shutting_down, active_pid) = {
                let c = cap.lock().unwrap();
                (c.shutting_down, c.active.as_ref().map(|a| a.pid))
            };
            if shutting_down {
                continue;
            }

            if let Some(pid) = active_pid {
                // Captura ativa: encerra quando o jogo fecha; se o PresentMon sair (ex.: anti-cheat),
                // mantém o coletor de fallback GPU/CPU/VRAM rodando até o jogo fechar.
                sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), true, kind);
                let mut c = cap.lock().unwrap();
                let game_alive = sys.process(Pid::from_u32(pid)).is_some();
                if !game_alive {
                    let (r, restore_win) = c.finish_with_restore();
                    // Se o daemon standby estava caído (jogo abriu antes do VONRYX), agenda retomada em ~6s
                    // (tempo suficiente para o serviço anti-cheat descarregar após fechar o jogo).
                    if c.daemon.is_none() && can_trace_etw() {
                        c.last_daemon_attempt = Instant::now().checked_sub(Duration::from_secs(24));
                    }
                    let st = c.status();
                    drop(c);
                    if let Some(res) = r {
                        on_session(res);
                    }
                    on_change(st);
                    if restore_win {
                        logger::info("CAPTURE", "monitoramento encerrado; reabrindo janela principal");
                        on_restore();
                    }
                } else {
                    let daemon_attached = c.active.as_ref().is_some_and(|a| a.daemon_attached);
                    if daemon_attached {
                        let _ = c.reap_dead_daemon();
                        let daemon_dead = c.daemon.is_none();
                        if daemon_dead {
                            if let Some(a) = c.active.as_mut() {
                                if !a.fallback_active {
                                    a.fallback_active = true;
                                    let st = c.status();
                                    drop(c);
                                    on_change(st);
                                }
                            }
                        }
                    } else {
                        let done_info = c
                            .active
                            .as_ref()
                            .filter(|a| !a.fallback_active)
                            .and_then(|a| a.done_file.as_ref())
                            .filter(|p| p.exists())
                            .map(|p| std::fs::read_to_string(p).unwrap_or_default());
                        if let Some(msg) = done_info {
                            let trimmed = msg.trim();
                            if !trimmed.is_empty() && trimmed != "ok" {
                                logger::warn("CAPTURE", format!("relay PresentMon saiu cedo: {trimmed}"));
                                let friendly = friendly_pm_error(trimmed);
                                if !friendly.is_empty() {
                                    c.last_error = friendly;
                                }
                            }
                            if let Some(a) = c.active.as_mut() {
                                a.fallback_active = true;
                            }
                            let st = c.status();
                            drop(c);
                            on_change(st);
                        }
                    }
                }
                continue;
            }

            // Ocioso com permissão ETW direta: garante que a sessão standby volte a ficar pronta caso tenha caído antes
            if can_trace_etw() {
                let mut c = cap.lock().unwrap();
                if c.shutting_down {
                    continue;
                }
                let _ = c.reap_dead_daemon();
                if c.daemon.is_none() {
                    if let Err(e) = c.ensure_daemon(false) {
                        logger::warn("CAPTURE", format!("falha ao rearmar PresentMon standby: {e}"));
                    }
                }
            }

            // Se o usuário clicou em "Jogar" (sem medir) e já identificamos o PID do jogo,
            // acompanha de forma ultraleve até o processo fechar para reabrir o VONRYX automaticamente.
            let watched_no_measure = {
                let c = cap.lock().unwrap();
                c.launch_intent
                    .as_ref()
                    .filter(|i| i.mode == LaunchMode::NoMeasure)
                    .and_then(|i| i.seen_pid.map(|pid| (i.game_id.clone(), pid, i.restore_on_exit)))
            };
            if let Some((watched_gid, watched_pid, restore_win)) = watched_no_measure {
                if is_pid_alive_fast(watched_pid) {
                    continue;
                }
                sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
                let list = games.lock().unwrap().clone();
                let same_game: Vec<Game> = list.into_iter().filter(|g| g.id == watched_gid).collect();
                if let Some((g, _, new_pid, mem)) = find_running(&sys, &same_game) {
                    if g.exe_path.is_some() || mem >= LAUNCHED_MIN_GAME_MEM {
                        let mut c = cap.lock().unwrap();
                        if let Some(i) = c.launch_intent.as_mut() {
                            i.seen_pid = Some(new_pid);
                        }
                        c.skip_pid = Some(new_pid);
                        continue;
                    }
                }
                {
                    let mut c = cap.lock().unwrap();
                    c.launch_intent = None;
                    if c.skip_pid == Some(watched_pid) {
                        c.skip_pid = None;
                    }
                }
                if restore_win {
                    logger::info("CAPTURE", format!("jogo encerrado ({watched_gid}); reabrindo janela principal"));
                    on_restore();
                }
                continue;
            }

            // Monitora automaticamente quando auto_monitor está ligado e já há permissão ETW (ou relay ativo na sessão)
            let auto_allowed = store::load_config().auto_monitor
                && (can_trace_etw() || cap.lock().unwrap().relay_alive());
            let has_launch_intent = {
                let mut c = cap.lock().unwrap();
                if let Some(intent) = &c.launch_intent {
                    let expired = intent.at.elapsed() > Duration::from_secs(120);
                    if expired && intent.seen_pid.is_none() {
                        c.launch_intent = None;
                    }
                }
                c.launch_intent.is_some()
            };
            if !auto_allowed && !has_launch_intent {
                continue;
            }
            sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
            let list = games.lock().unwrap().clone();
            if let Some((g, exe, pid, mem)) = find_running(&sys, &list) {
                let mut c = cap.lock().unwrap();
                let intent_mode = c
                    .launch_intent
                    .as_ref()
                    .filter(|i| i.game_id == g.id)
                    .map(|i| i.mode);

                // Usuário clicou em "Jogar" (sem medir): ignora na captura e acompanha até fechar para reabrir o app
                if intent_mode == Some(LaunchMode::NoMeasure) {
                    c.skip_pid = Some(pid);
                    if g.exe_path.is_some() || mem >= LAUNCHED_MIN_GAME_MEM {
                        if let Some(i) = c.launch_intent.as_mut() {
                            i.seen_pid = Some(pid);
                        }
                    }
                    continue;
                }

                // Se auto_monitor não está permitido, só captura o jogo explicitamente aberto com "Jogar e medir"
                if !auto_allowed && intent_mode != Some(LaunchMode::Measure) {
                    continue;
                }

                let is_forced = intent_mode == Some(LaunchMode::Measure);
                let min_mem = if is_forced { LAUNCHED_MIN_GAME_MEM } else { MIN_GAME_MEM };
                if c.skip_pid == Some(pid) || mem < min_mem {
                    continue;
                }
                let restore_on_exit = if is_forced {
                    c.launch_intent.take().is_some_and(|i| i.restore_on_exit)
                } else {
                    false
                };
                match c.start_with_restore(g, exe, pid, restore_on_exit) {
                    Ok(()) => {}
                    Err(e) => c.last_error = e,
                }
                let st = c.status();
                drop(c);
                on_change(st);
            } else {
                let mut c = cap.lock().unwrap();
                c.skip_pid = None;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_launched_sets_measure_and_no_measure_intents() {
        let cap = Arc::new(Mutex::new(Capture::default()));
        note_launched(&cap, "steam:292030", false);
        {
            let g = cap.lock().unwrap();
            let i = g.launch_intent.as_ref().unwrap();
            assert_eq!(i.game_id, "steam:292030");
            assert_eq!(i.mode, LaunchMode::NoMeasure);
            assert!(i.restore_on_exit);
        }

        cap.lock().unwrap().skip_pid = Some(9999);
        note_launched(&cap, "steam:292030", true);
        {
            let g = cap.lock().unwrap();
            assert_eq!(g.skip_pid, None);
            let i = g.launch_intent.as_ref().unwrap();
            assert_eq!(i.mode, LaunchMode::Measure);
            assert!(i.restore_on_exit);
        }
    }

    #[test]
    fn live_tracker_switches_when_swapchain_is_recreated_and_peek_is_non_destructive() {
        let mut tr = LiveTracker::default();
        tr.push_line("Application,ProcessID,SwapChainAddress,FrameTime,GPUBusy");
        // Swapchain antiga apresenta 200 frames a ~60 FPS
        for _ in 0..200 {
            tr.push_line("g.exe,1,0xOLD,16.6,14.0");
        }
        let peek1 = tr.peek();
        assert_eq!(peek1.0, 200);
        assert!((peek1.1 - 60.2).abs() < 1.0);
        // peek() não deve consumir bucket nem gerar ponto no histórico
        assert!(peek1.8.is_empty());

        let tick1 = tr.take_tick();
        assert_eq!(tick1.8.len(), 1);

        // Jogo recria a swapchain (0xNEW) a ~125 FPS — com janela deslizante de 120 frames,
        // precisa assumir rapidamente sem esperar 200+ frames!
        for _ in 0..90 {
            tr.push_line("g.exe,1,0xNEW,8.0,7.2");
        }
        let (_, fps2, _, _, ft2, ..) = tr.take_tick();
        assert!(fps2 > 100.0, "esperava FPS da nova swapchain (>100), veio {fps2}");
        assert!(ft2 < 10.0, "esperava frametime ~8ms, veio {ft2}");
    }

    #[test]
    fn clean_adhoc_name_prefers_title_or_clean_stem() {
        assert_eq!(clean_adhoc_name(Some("VALORANT  "), "VALORANT-Win64-Shipping.exe"), "VALORANT");
        assert_eq!(clean_adhoc_name(Some(""), "MyGame-Win64-Shipping.exe"), "MyGame");
        assert_eq!(clean_adhoc_name(None, "Minecraft.Windows.exe"), "Minecraft.Windows");
    }

    #[test]
    fn csv_pid_router_caches_header_filters_by_pid_and_reuses_across_games() {
        let mut router = CsvPidRouter::new();
        let mut sink: Option<ActiveSink> = None;

        // 1) Antes de qualquer jogo abrir, outro app emite o cabeçalho + um frame (descartado sem sink)
        assert!(!router.process_line(
            "\u{feff}Application,ProcessID,SwapChainAddress,FrameTime,GPUBusy",
            &mut sink,
        ));
        assert!(!router.process_line("chrome.exe,999,0xC,16.6,2.0", &mut sink));

        // 2) Jogo 1 (ex.: BF6 com nome `<unknown>` sob anti-cheat, PID 25340) conecta o sink
        let tmp1 = std::env::temp_dir().join("vonryx_router_test_1.csv");
        let tr1 = Arc::new(Mutex::new(LiveTracker::default()));
        sink = Some(ActiveSink {
            target_pid: 25340,
            header_written: false,
            writer: File::create(&tmp1).ok().map(BufWriter::new),
            tracker: tr1.clone(),
            last_flush: Instant::now(),
            frames: 0,
        });

        // Outro processo é ignorado
        assert!(!router.process_line("chrome.exe,999,0xC,16.6,2.0", &mut sink));
        // Frames do PID 25340 (mesmo com Application == "<unknown>") entram no tracker e no CSV
        for _ in 0..30 {
            assert!(router.process_line("<unknown>,25340,0xBF6,8.0,7.2", &mut sink));
        }

        // Flush e fecha CSV do jogo 1
        let s1 = sink.take().unwrap();
        assert_eq!(s1.frames, 30);
        drop(s1.writer);

        let (frames1, fps1, ..) = tr1.lock().unwrap().take_tick();
        assert_eq!(frames1, 30);
        assert!((fps1 - 125.0).abs() < 0.2);

        let m1 = metrics::from_reader(File::open(&tmp1).unwrap()).unwrap();
        let _ = std::fs::remove_file(&tmp1);
        assert_eq!(m1.frames, 30);
        assert!((m1.avg_fps - 125.0).abs() < 0.2);

        // 3) Jogo 2 (PID 4242) reaproveita o cabeçalho em cache na mesma sessão ETW standby
        let tmp2 = std::env::temp_dir().join("vonryx_router_test_2.csv");
        let tr2 = Arc::new(Mutex::new(LiveTracker::default()));
        sink = Some(ActiveSink {
            target_pid: 4242,
            header_written: false,
            writer: File::create(&tmp2).ok().map(BufWriter::new),
            tracker: tr2.clone(),
            last_flush: Instant::now(),
            frames: 0,
        });
        for _ in 0..20 {
            assert!(router.process_line("witcher3.exe,4242,0xW3,10.0,9.0", &mut sink));
        }
        drop(sink.take());

        let m2 = metrics::from_reader(File::open(&tmp2).unwrap()).unwrap();
        let _ = std::fs::remove_file(&tmp2);
        assert_eq!(m2.frames, 20);
        assert!((m2.avg_fps - 100.0).abs() < 0.2);
    }

    #[test]
    fn friendly_pm_error_explains_anticheat_access_denied() {
        let msg = friendly_pm_error("error: failed to start trace session: access denied.");
        assert!(msg.contains("Anti-cheat"), "esperava menção ao anti-cheat, veio: {msg}");
        assert!(friendly_pm_error("").is_empty());
    }

    #[test]
    fn relay_cli_args_roundtrip_with_spaces_and_apostrophes() {
        let csv = PathBuf::from(r"C:\Users\O'Brien\AppData\Local\VONRYX\captures\12345.csv");
        let stop = PathBuf::from(r"C:\Users\O'Brien\AppData\Local\VONRYX\captures\12345.stop");
        let done = PathBuf::from(r"C:\Users\O'Brien\AppData\Local\VONRYX\captures\12345.done");
        let args = build_relay_cli_args(12345, &csv, &stop, &done);
        let parsed = parse_relay_cli_args(&args).expect("esperava parse válido");
        assert_eq!(parsed.pid, 12345);
        assert_eq!(parsed.csv, csv);
        assert_eq!(parsed.stop_file, stop);
        assert_eq!(parsed.done_file, done);
        assert!(parse_relay_cli_args(["--minimized"]).is_none());
    }

    #[test]
    fn minecraft_java_detector_distinguishes_game_from_sklauncher() {
        let sk_cmd: Vec<std::ffi::OsString> = vec![
            "javaw.exe".into(),
            "-Xmx512M".into(),
            "-jar".into(),
            r"C:\Users\Test\AppData\Roaming\sklauncher\SKlauncher.jar".into(),
        ];
        assert!(!is_minecraft_java_proc(
            "javaw.exe",
            r"c:\users\test\appdata\roaming\sklauncher\jre\bin\javaw.exe",
            &sk_cmd,
        ));
        assert!(!is_minecraft_java_proc(
            "javaw.exe",
            r"c:\program files\java\bin\javaw.exe",
            &["javaw.exe".into(), "-jar".into(), "sklauncher-fx.jar".into()],
        ));

        let mc_cmd: Vec<std::ffi::OsString> = vec![
            "javaw.exe".into(),
            "-Xmx8192M".into(),
            "cpw.mods.bootstraplauncher.BootstrapLauncher".into(),
        ];
        assert!(is_minecraft_java_proc(
            "javaw.exe",
            r"c:\program files\java\jdk-21\bin\javaw.exe",
            &mc_cmd,
        ));
    }

    #[test]
    fn stop_and_shutdown_pauses_monitor_and_resume_restores_it() {
        let cap: Shared = Arc::new(Mutex::new(Capture::default()));
        assert!(!cap.lock().unwrap().shutting_down);
        let (sess, st) = stop_and_shutdown(&cap);
        assert!(sess.is_none());
        assert!(!st.active);
        assert!(cap.lock().unwrap().shutting_down);
        resume_monitor(&cap);
        assert!(!cap.lock().unwrap().shutting_down);
    }

    #[test]
    fn standby_relay_cli_roundtrip_and_etw_group_check() {
        let dir = PathBuf::from(r"C:\Users\Teste\AppData\Local\VONRYX\captures\relay_4242");
        let args = build_standby_relay_cli_args(&dir, 4242);
        let parsed = parse_standby_relay_cli_args(args).expect("parse standby relay args");
        assert_eq!(parsed.dir, dir);
        assert_eq!(parsed.parent_pid, 4242);
        assert!(parse_standby_relay_cli_args(["--other"]).is_none());
        // Garante que a verificação Win32 do grupo S-1-5-32-559 executa sem falhas
        let _ = can_trace_etw();
    }
}
