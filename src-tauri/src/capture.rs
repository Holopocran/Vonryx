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
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FILE_SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
const SESSION_NAME: &str = "VONRYX";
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
    pub sys: Option<SysSample>,
}

const SWAP_WINDOW: usize = 120;

/// Acumulador em memória alimentado em tempo real pelo pipe `--output_stdout` do PresentMon.
#[derive(Default)]
pub struct LiveTracker {
    i_ft: Option<usize>,
    i_gpu: Option<usize>,
    i_swap: Option<usize>,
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

        // Ignora pausas longas (>500ms, ex.: Alt+Tab ou loading congelado) na janela viva de FPS
        if ft >= 500.0 {
            return;
        }

        self.bucket_sum += ft;
        self.bucket_cnt += 1;
        if self.window_ft.len() >= 600 {
            self.window_ft.pop_front();
        }
        self.window_ft.push_back(ft);

        if let Some(i_gpu) = self.i_gpu {
            if let Some(gb) = cols.get(i_gpu).and_then(|v| v.trim().parse::<f64>().ok()) {
                if gb >= 0.0 && gb <= ft * 1.5 {
                    if self.window_gpu.len() >= 180 {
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
            if self.history_ms.len() >= 42 {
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

struct Active {
    game: Game,
    exe: String,
    pid: u32,
    csv: PathBuf,
    stop_file: Option<PathBuf>,
    done_file: Option<PathBuf>,
    helper_script: Option<PathBuf>,
    child: Option<Child>,
    reader_handle: Option<JoinHandle<()>>,
    live_tracker: Option<Arc<Mutex<LiveTracker>>>,
    sampler: Option<SysSampler>,
    fallback_active: bool,
    save_session: bool,
    started: Instant,
    started_at: String,
}

fn ps_single_quote(s: &str) -> String {
    s.replace('\'', "''")
}

/// Gera o script PowerShell elevado que roda o PresentMon em `--output_stdout`, grava o CSV com
/// `FileShare.ReadWrite | Delete` (permitindo leitura ao vivo pelo overlay sem lock exclusivo) e
/// encerra o PresentMon de forma limpa (também elevado) quando o jogo fecha ou `stop_file` aparece.
fn build_elevated_relay_script(
    pm: &std::path::Path,
    pid: u32,
    csv: &std::path::Path,
    stop_file: &std::path::Path,
    done_file: &std::path::Path,
) -> String {
    let pm_q = ps_single_quote(&pm.to_string_lossy());
    let csv_q = ps_single_quote(&csv.to_string_lossy());
    let stop_q = ps_single_quote(&stop_file.to_string_lossy());
    let done_q = ps_single_quote(&done_file.to_string_lossy());
    format!(
        r#"$ErrorActionPreference = 'SilentlyContinue'
$pm = '{pm_q}'
$targetPid = {pid}
$csv = '{csv_q}'
$stopFile = '{stop_q}'
$doneFile = '{done_q}'
$session = '{SESSION_NAME}'

$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = $pm
$psi.Arguments = "--process_id $targetPid --output_stdout --session_name $session --stop_existing_session --terminate_on_proc_exit --no_console_stats --no_track_input --set_circular_buffer_size 16384 --v2_metrics"
$psi.UseShellExecute = $false
$psi.RedirectStandardOutput = $true
$psi.RedirectStandardError = $true
$psi.CreateNoWindow = $true

$proc = New-Object System.Diagnostics.Process
$proc.StartInfo = $psi
if (-not $proc.Start()) {{
  try {{ [System.IO.File]::WriteAllText($doneFile, 'start_failed') }} catch {{}}
  exit 1
}}
try {{ $proc.BeginErrorReadLine() }} catch {{}}

$share = [System.IO.FileShare]::ReadWrite -bor [System.IO.FileShare]::Delete
$fs = New-Object System.IO.FileStream($csv, [System.IO.FileMode]::Create, [System.IO.FileAccess]::Write, $share)
$sw = New-Object System.IO.StreamWriter($fs, [System.Text.UTF8Encoding]::new($false))
$sw.AutoFlush = $false

$watcher = [powershell]::Create()
[void]$watcher.AddScript({{
  param($pmPath, $tPid, $sFile, $sess, $pmProc)
  while (-not $pmProc.HasExited) {{
    Start-Sleep -Milliseconds 300
    $shouldStop = Test-Path -LiteralPath $sFile
    if (-not $shouldStop) {{
      try {{ [void][System.Diagnostics.Process]::GetProcessById($tPid) }} catch {{ $shouldStop = $true }}
    }}
    if ($shouldStop) {{
      try {{
        $t = Start-Process -FilePath $pmPath -ArgumentList '--terminate_existing_session','--session_name',$sess -WindowStyle Hidden -PassThru
        if ($t) {{ [void]$t.WaitForExit(1500) }}
      }} catch {{}}
      if (-not $pmProc.HasExited) {{
        Start-Sleep -Milliseconds 300
        if (-not $pmProc.HasExited) {{ try {{ $pmProc.Kill() }} catch {{}} }}
      }}
      break
    }}
  }}
}}).AddArgument($pm).AddArgument($targetPid).AddArgument($stopFile).AddArgument($session).AddArgument($proc)
$watchHandle = $watcher.BeginInvoke()

try {{
  $lastFlush = [System.Diagnostics.Stopwatch]::StartNew()
  $lines = 0
  while ($null -ne ($line = $proc.StandardOutput.ReadLine())) {{
    $sw.WriteLine($line)
    $lines++
    if ($lines -eq 1 -or $lastFlush.ElapsedMilliseconds -ge 250) {{
      $sw.Flush()
      $lastFlush.Restart()
    }}
  }}
}} finally {{
  try {{ $sw.Flush(); $sw.Dispose() }} catch {{}}
  try {{ $fs.Dispose() }} catch {{}}
  try {{ if (-not $proc.HasExited) {{ $proc.Kill() }} }} catch {{}}
  try {{ $watcher.EndInvoke($watchHandle); $watcher.Dispose() }} catch {{}}
  try {{ [System.IO.File]::WriteAllText($doneFile, 'ok') }} catch {{}}
  try {{ Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force }} catch {{}}
}}
"#
    )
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
}

#[derive(Default)]
pub struct Capture {
    active: Option<Active>,
    last_error: String,
    /// Jogos ignorados até fecharem (usuário parou a captura manualmente ou escolheu "Jogar" sem medir)
    skip_pid: Option<u32>,
    /// Intenção explícita do usuário ao clicar em "Jogar" ou "Jogar e medir"
    launch_intent: Option<LaunchIntent>,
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

    pub fn status(&self) -> CaptureStatus {
        match &self.active {
            Some(a) => CaptureStatus {
                active: true,
                game_name: a.game.name.clone(),
                exe: a.exe.clone(),
                pid: a.pid,
                elapsed_s: a.started.elapsed().as_secs(),
                elevated: elevated(),
                last_error: self.last_error.clone(),
                fallback_active: a.fallback_active,
                ad_hoc: !a.save_session,
            },
            None => CaptureStatus { elevated: elevated(), last_error: self.last_error.clone(), ..Default::default() },
        }
    }

    fn start(&mut self, game: Game, exe: String, pid: u32) -> Result<(), String> {
        self.start_inner(game, exe, pid, true)
    }

    fn start_inner(&mut self, game: Game, exe: String, pid: u32, save_session: bool) -> Result<(), String> {
        if self.active.is_some() {
            return Err("Já existe uma captura em andamento".into());
        }
        let pm = presentmon_path();
        if !pm.exists() {
            return Err(format!("PresentMon não encontrado em {}", pm.display()));
        }
        logger::info(
            "CAPTURE",
            format!(
                "iniciando captura game={} exe={} pid={} elevated={} save_session={save_session}",
                game.name,
                exe,
                pid,
                elevated()
            ),
        );
        let csv = store::dir("captures").join(format!("{}_{}.csv", pid, chrono::Local::now().format("%Y%m%d_%H%M%S")));

        let (child, reader_handle, live_tracker, stop_file, done_file, helper_script, uac_declined) = if elevated() {
            // Modo elevado: usa --output_stdout para receber os frames em tempo real (sem lock exclusivo no CSV)
            // --no_track_input evita flood de ETW de mouses 1000-8000Hz estourando o buffer circular do PresentMon
            // --set_circular_buffer_size 16384 dá 8x mais folga contra perda de eventos em jogos 144-240+ FPS.
            let args = [
                "--process_id".to_string(), pid.to_string(),
                "--output_stdout".into(),
                "--session_name".into(), SESSION_NAME.into(),
                "--stop_existing_session".into(),
                "--terminate_on_proc_exit".into(),
                "--no_console_stats".into(),
                "--no_track_input".into(),
                "--set_circular_buffer_size".into(), "16384".into(),
                "--v2_metrics".into(),
            ];
            let mut ch = Command::new(&pm)
                .args(&args)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| format!("Falha ao iniciar PresentMon: {e}"))?;

            let stdout = ch.stdout.take();
            let tracker = Arc::new(Mutex::new(LiveTracker::default()));
            let tracker_bg = tracker.clone();
            let csv_bg = csv.clone();
            let handle = std::thread::spawn(move || {
                let Some(out) = stdout else { return };
                let mut writer = File::create(&csv_bg).ok().map(BufWriter::new);
                let reader = BufReader::new(out);
                for line in reader.lines().map_while(Result::ok) {
                    if let Some(w) = writer.as_mut() {
                        let _ = writeln!(w, "{line}");
                    }
                    if let Ok(mut g) = tracker_bg.lock() {
                        g.push_line(&line);
                    }
                }
                if let Some(mut w) = writer {
                    let _ = w.flush();
                }
            });
            (Some(ch), Some(handle), Some(tracker), None, None, None, false)
        } else {
            // Sem privilégio: pede elevação via helper PowerShell (1 clique no UAC) que roda o PresentMon
            // com `--output_stdout` e grava o CSV com `FileShare.ReadWrite | Delete`, permitindo que o
            // overlay leia o FPS ao vivo sem lock exclusivo e que o PresentMon encerre limpo ao fechar o jogo.
            let stop_p = csv.with_extension("stop");
            let done_p = csv.with_extension("done");
            let script_p = csv.with_extension("ps1");
            let script = build_elevated_relay_script(&pm, pid, &csv, &stop_p, &done_p);
            std::fs::write(&script_p, script)
                .map_err(|e| format!("Falha ao preparar captura elevada: {e}"))?;

            let script_q = ps_single_quote(&script_p.to_string_lossy());
            let ps = format!(
                "Start-Process -FilePath 'powershell.exe' -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-WindowStyle','Hidden','-File','\"{script_q}\"' -Verb RunAs -WindowStyle Hidden"
            );
            let status = Command::new("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| format!("Falha ao pedir elevação: {e}"))?;
            if !status.success() {
                let _ = std::fs::remove_file(&script_p);
                (None, None, None, None, None, None, true)
            } else {
                (None, None, None, Some(stop_p), Some(done_p), Some(script_p), false)
            }
        };
        if uac_declined {
            self.last_error = "Permissão de administrador recusada — medindo apenas GPU/CPU/VRAM".into();
        } else {
            self.last_error.clear();
        }
        self.active = Some(Active {
            game,
            exe,
            pid,
            csv,
            stop_file,
            done_file,
            helper_script,
            child,
            reader_handle,
            live_tracker,
            sampler: Some(SysSampler::start()),
            fallback_active: uac_declined,
            save_session,
            started: Instant::now(),
            started_at: chrono::Local::now().to_rfc3339(),
        });
        Ok(())
    }

    /// Encerra a captura atual, processa o CSV (ou fallback GPU/CPU/VRAM se anti-cheat bloqueou) e salva a sessão.
    fn finish(&mut self) -> Option<Result<Session, String>> {
        let mut a = self.active.take()?;
        let pm = presentmon_path();
        if let Some(stop_p) = &a.stop_file {
            // Modo não-elevado: sinaliza o helper PowerShell elevado para encerrar o PresentMon e fechar o CSV
            let _ = std::fs::write(stop_p, b"stop");
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline {
                if a.done_file.as_ref().is_some_and(|d| d.exists()) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        } else {
            // Modo elevado: pede encerramento limpo via ETW para o PresentMon encerrar e fechar stdout/CSV sem truncar
            let _ = Command::new(&pm)
                .args(["--terminate_existing_session", "--session_name", SESSION_NAME])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
            if let Some(c) = a.child.as_mut() {
                let deadline = Instant::now() + Duration::from_secs(2);
                while Instant::now() < deadline {
                    if c.try_wait().ok().flatten().is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                if c.try_wait().ok().flatten().is_none() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            } else {
                std::thread::sleep(Duration::from_millis(700));
            }
        }
        if let Some(h) = a.reader_handle.take() {
            let _ = h.join();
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
            if let Some(p) = &a.helper_script {
                let _ = std::fs::remove_file(p);
            }
            return None;
        }
        let result = (|| {
            let pm_res = OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_ALL)
                .open(&a.csv)
                .map_err(|_| {
                    if elevated() {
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
        if let Some(p) = &a.helper_script {
            let _ = std::fs::remove_file(p);
        }
        if let Err(e) = &result {
            self.last_error = e.clone();
        }
        Some(result)
    }
}

/// Encontra o processo principal de um jogo em execução (correspondência exata do .exe ou maior RAM dentro da pasta).
fn find_running(sys: &System, games: &[Game]) -> Option<(Game, String, u32, u64)> {
    let mut best: Option<(Game, String, u32, u64)> = None;
    for p in sys.processes().values() {
        let Some(exe) = p.exe() else { continue };
        let exe_low = exe.to_string_lossy().to_lowercase();
        let name = p.name().to_string_lossy().to_lowercase();
        let skip_helper = name.contains("crash") || name.contains("launcher") || name.contains("helper") || name.contains("updater");
        for g in games {
            let matched = if let Some(target_exe) = &g.exe_path {
                exe_low == target_exe.to_lowercase()
            } else {
                if skip_helper {
                    continue;
                }
                let dir = g.install_dir.to_lowercase();
                let dir = dir.trim_end_matches('\\');
                dir.len() > 3 && exe_low.starts_with(&format!("{dir}\\"))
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
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet).with_memory(),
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
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    let proc_info = sys
        .process(target_pid)
        .ok_or_else(|| format!("Processo {fg_pid} não encontrado"))?;
    let exe_name = proc_info.name().to_string_lossy().to_string();
    let exe_path = proc_info.exe().map(|p| p.to_string_lossy().to_string());

    let matched = exe_path
        .as_deref()
        .and_then(|p| match_game_by_exe(games, &p.to_lowercase()));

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
                cover_url: None,
                hero_url: None,
                exe_path,
                custom: false,
                genres: Vec::new(),
                developer: None,
                release_year: None,
            },
            false,
        )
    };

    let mut c = cap.lock().unwrap();
    if c.active.is_some() {
        return Ok(c.status());
    }
    if save_session {
        c.skip_pid = None;
        c.launch_intent = None;
    }
    c.start_inner(game, exe_name, fg_pid, save_session)?;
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
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet).with_memory(),
    );
    let list = [game.clone()];
    let Some((g, exe, pid, _)) = find_running(&sys, &list) else {
        return Ok(false);
    };
    let mut c = cap.lock().unwrap();
    c.skip_pid = None;
    c.launch_intent = None;
    c.start(g, exe, pid)?;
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
    });
}

/// Encerra qualquer captura ativa ao sair do aplicativo.
pub fn shutdown(cap: &Shared) {
    let mut c = cap.lock().unwrap();
    if c.active.is_some() {
        let _ = c.finish();
    }
}

/// Loop leve em segundo plano: a cada 3 s verifica se algum jogo abriu/fechou.
pub fn spawn_monitor<F, G>(cap: Shared, games: Arc<Mutex<Vec<Game>>>, on_change: F, on_session: G)
where
    F: Fn(CaptureStatus) + Send + 'static,
    G: Fn(Result<Session, String>) + Send + 'static,
{
    std::thread::spawn(move || {
        let Ok(mut sys) = System::new() else {
            return;
        };
        let kind = ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet).with_memory();
        loop {
            std::thread::sleep(Duration::from_secs(3));
            let active_pid = cap.lock().unwrap().active.as_ref().map(|a| a.pid);

            if let Some(pid) = active_pid {
                // Captura ativa: encerra quando o jogo fecha; se só o PresentMon sair (ex.: anti-cheat),
                // mantém o coletor de fallback GPU/CPU/VRAM rodando até o jogo fechar.
                sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), true, kind);
                let mut c = cap.lock().unwrap();
                let game_alive = sys.process(Pid::from_u32(pid)).is_some();
                if !game_alive {
                    let r = c.finish();
                    let st = c.status();
                    drop(c);
                    if let Some(res) = r {
                        on_session(res);
                    }
                    on_change(st);
                } else if let Some(a) = c.active.as_mut() {
                    let pm_exited = a
                        .child
                        .as_mut()
                        .map(|ch| ch.try_wait().ok().flatten().is_some())
                        .unwrap_or(false);
                    if pm_exited {
                        a.child = None;
                        if !a.fallback_active {
                            a.fallback_active = true;
                            let st = c.status();
                            drop(c);
                            on_change(st);
                        }
                    }
                }
                continue;
            }

            // Monitora se (auto_monitor ligado e elevado) OU se o usuário clicou em "Jogar e medir"
            let auto_allowed = store::load_config().auto_monitor && elevated();
            let pending_measure = {
                let mut c = cap.lock().unwrap();
                if let Some(intent) = &c.launch_intent {
                    let expired = intent.at.elapsed() > Duration::from_secs(120);
                    if expired && intent.seen_pid.is_none() {
                        c.launch_intent = None;
                    }
                }
                c.launch_intent
                    .as_ref()
                    .is_some_and(|i| i.mode == LaunchMode::Measure)
            };
            if !auto_allowed && !pending_measure {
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

                // Usuário clicou em "Jogar" (sem medir): ignora este processo até o jogo fechar
                if intent_mode == Some(LaunchMode::NoMeasure) {
                    if let Some(i) = c.launch_intent.as_mut() {
                        i.seen_pid = Some(pid);
                    }
                    c.skip_pid = Some(pid);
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
                if is_forced {
                    c.launch_intent = None;
                }
                match c.start(g, exe, pid) {
                    Ok(()) => {}
                    Err(e) => c.last_error = e,
                }
                let st = c.status();
                drop(c);
                on_change(st);
            } else {
                let mut c = cap.lock().unwrap();
                c.skip_pid = None;
                if c.launch_intent
                    .as_ref()
                    .is_some_and(|i| i.mode == LaunchMode::NoMeasure && i.seen_pid.is_some())
                {
                    c.launch_intent = None;
                }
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
        }

        cap.lock().unwrap().skip_pid = Some(9999);
        note_launched(&cap, "steam:292030", true);
        {
            let g = cap.lock().unwrap();
            assert_eq!(g.skip_pid, None);
            let i = g.launch_intent.as_ref().unwrap();
            assert_eq!(i.mode, LaunchMode::Measure);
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
    fn elevated_relay_script_parses_in_powershell() {
        let tmp = std::env::temp_dir().join("vonryx_relay_parse_test.ps1");
        let script = build_elevated_relay_script(
            std::path::Path::new(r"C:\Program Files\VONRYX\presentmon.exe"),
            12345,
            std::path::Path::new(r"C:\Users\O'Brien\AppData\Local\VONRYX\captures\12345.csv"),
            std::path::Path::new(r"C:\Users\O'Brien\AppData\Local\VONRYX\captures\12345.stop"),
            std::path::Path::new(r"C:\Users\O'Brien\AppData\Local\VONRYX\captures\12345.done"),
        );
        std::fs::write(&tmp, &script).unwrap();
        let check = format!(
            "$t=$null;$e=$null;[void][System.Management.Automation.Language.Parser]::ParseFile('{}',[ref]$t,[ref]$e); if($e.Count -gt 0){{ $e | ForEach-Object {{ Write-Error $_.Message }}; exit 1 }}",
            ps_single_quote(&tmp.to_string_lossy())
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command", &check])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert!(
            out.status.success(),
            "PowerShell parse error: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
