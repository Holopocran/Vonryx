//! Monitoramento de jogos em execução e captura de frames via PresentMon.

use crate::games::Game;
use crate::metrics;
use crate::store::{self, Session};
use crate::telemetry::{self, SysSample, SysSampler};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const SESSION_NAME: &str = "VONRYX";
/// Processo do jogo precisa usar pelo menos isso de RAM para ser considerado "carregado".
const MIN_GAME_MEM: u64 = 400 * 1024 * 1024;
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

/// Acumulador em memória alimentado em tempo real pelo pipe `--output_stdout` do PresentMon.
#[derive(Default)]
pub struct LiveTracker {
    i_ft: Option<usize>,
    i_gpu: Option<usize>,
    i_swap: Option<usize>,
    swap_counts: HashMap<String, usize>,
    main_swap: Option<String>,
    main_swap_count: usize,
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
        if let Some(i_swap) = self.i_swap {
            if let Some(sw) = cols.get(i_swap) {
                let sw = sw.trim();
                let count = if let Some(c) = self.swap_counts.get_mut(sw) {
                    *c += 1;
                    *c
                } else {
                    self.swap_counts.insert(sw.to_string(), 1);
                    1
                };
                if count >= self.main_swap_count {
                    self.main_swap_count = count;
                    if self.main_swap.as_deref() != Some(sw) {
                        self.main_swap = Some(sw.to_string());
                    }
                }
                if self.main_swap.as_deref() != Some(sw) {
                    return;
                }
            }
        }

        self.total_frames += 1;
        self.last_frame_at = Some(Instant::now());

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

    /// Consome o bucket atual (~500ms) e retorna as métricas instantâneas + curva atualizada.
    pub fn take_tick(&mut self) -> (usize, f64, f64, f64, f64, Option<f64>, usize, Option<f64>, Vec<f64>) {
        let stale = self
            .last_frame_at
            .map(|t| t.elapsed() > Duration::from_secs(3))
            .unwrap_or(true);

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

        if self.window_ft.is_empty() || stale {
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
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        if sorted.len() >= 12 {
            self.cached_median = sorted[sorted.len() / 2];
        }
        let p99 = sorted[((0.99 * (sorted.len() - 1) as f64).round() as usize).min(sorted.len() - 1)];
        let p999 = sorted[((0.999 * (sorted.len() - 1) as f64).round() as usize).min(sorted.len() - 1)];
        let low1 = if p99 > 0.0 { 1000.0 / p99 } else { 0.0 };
        let low01 = if p999 > 0.0 { 1000.0 / p999 } else { 0.0 };

        let gpu_pct = (!self.window_gpu.is_empty()).then(|| {
            let sum: f64 = self.window_gpu.iter().sum();
            round1(sum / self.window_gpu.len() as f64)
        });

        (
            self.total_frames,
            round1(fps),
            round1(low1),
            round1(low01),
            round1(ft),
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
    child: Option<Child>,
    reader_handle: Option<JoinHandle<()>>,
    live_tracker: Option<Arc<Mutex<LiveTracker>>>,
    sampler: Option<SysSampler>,
    fallback_active: bool,
    started: Instant,
    started_at: String,
}

#[derive(Default)]
pub struct Capture {
    active: Option<Active>,
    last_error: String,
    /// Jogos ignorados até fecharem (usuário parou a captura manualmente)
    skip_pid: Option<u32>,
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
    pub fn live_snapshot(&self) -> Option<LiveSnapshot> {
        let a = self.active.as_ref()?;
        let sys = a.sampler.as_ref().and_then(|s| s.latest());
        if let Some(tr) = &a.live_tracker {
            let mut g = tr.lock().unwrap();
            let (total_frames, fps, low1_fps, low01_fps, frametime_ms, pm_gpu_pct, stutters, stutter_ms, history_ms) =
                g.take_tick();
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
            },
            None => CaptureStatus { elevated: elevated(), last_error: self.last_error.clone(), ..Default::default() },
        }
    }

    fn start(&mut self, game: Game, exe: String, pid: u32) -> Result<(), String> {
        if self.active.is_some() {
            return Err("Já existe uma captura em andamento".into());
        }
        let pm = presentmon_path();
        if !pm.exists() {
            return Err(format!("PresentMon não encontrado em {}", pm.display()));
        }
        let csv = store::dir("captures").join(format!("{}_{}.csv", pid, chrono::Local::now().format("%Y%m%d_%H%M%S")));

        let (child, reader_handle, live_tracker) = if elevated() {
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
            (Some(ch), Some(handle), Some(tracker))
        } else {
            // Sem privilégio: pede elevação só para o PresentMon (1 clique no UAC) gravando em arquivo.
            let args = [
                "--process_id".to_string(), pid.to_string(),
                "--output_file".into(), csv.to_string_lossy().into(),
                "--session_name".into(), SESSION_NAME.into(),
                "--stop_existing_session".into(),
                "--terminate_on_proc_exit".into(),
                "--no_console_stats".into(),
                "--no_track_input".into(),
                "--set_circular_buffer_size".into(), "16384".into(),
                "--v2_metrics".into(),
            ];
            let quoted: Vec<String> = args.iter().map(|a| format!("'\"{}\"'", a.replace('\'', "''"))).collect();
            let ps = format!(
                "Start-Process -FilePath '{}' -ArgumentList {} -Verb RunAs -WindowStyle Hidden",
                pm.display(),
                quoted.join(",")
            );
            Command::new("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| format!("Falha ao pedir elevação: {e}"))?;
            (None, None, None)
        };
        self.last_error.clear();
        self.active = Some(Active {
            game,
            exe,
            pid,
            csv,
            child,
            reader_handle,
            live_tracker,
            sampler: Some(SysSampler::start()),
            fallback_active: false,
            started: Instant::now(),
            started_at: chrono::Local::now().to_rfc3339(),
        });
        Ok(())
    }

    /// Encerra a captura atual, processa o CSV (ou fallback GPU/CPU/VRAM se anti-cheat bloqueou) e salva a sessão.
    fn finish(&mut self) -> Option<Result<Session, String>> {
        let mut a = self.active.take()?;
        let pm = presentmon_path();
        // Pede encerramento limpo via ETW para o PresentMon encerrar e fechar stdout/CSV sem truncar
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
        if let Some(h) = a.reader_handle.take() {
            let _ = h.join();
        }
        let sys_sum = a.sampler.take().map(|s| s.stop()).unwrap_or_default();
        let result = (|| {
            let pm_res = File::open(&a.csv)
                .map_err(|_| {
                    if elevated() {
                        "Nenhum dado capturado".to_string()
                    } else {
                        "Nenhum dado capturado — o PresentMon precisa de permissão de administrador".to_string()
                    }
                })
                .and_then(metrics::from_reader);

            let (metrics_final, auto_label) = match pm_res {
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
                    if let Some(r) = c.finish() {
                        let st = c.status();
                        drop(c);
                        on_session(r);
                        on_change(st);
                    }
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

            // Monitoramento automático só quando elevado (evita um UAC a cada jogo aberto)
            if !store::load_config().auto_monitor || !elevated() {
                continue;
            }
            sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
            let list = games.lock().unwrap().clone();
            if let Some((g, exe, pid, mem)) = find_running(&sys, &list) {
                let mut c = cap.lock().unwrap();
                if c.skip_pid == Some(pid) || mem < MIN_GAME_MEM {
                    continue;
                }
                match c.start(g, exe, pid) {
                    Ok(()) => {}
                    Err(e) => c.last_error = e,
                }
                let st = c.status();
                drop(c);
                on_change(st);
            } else {
                cap.lock().unwrap().skip_pid = None;
            }
        }
    });
}
