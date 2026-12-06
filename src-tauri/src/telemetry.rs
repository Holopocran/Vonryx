//! Coletor leve de telemetria de sistema (GPU 3D %, CPU % e VRAM dedicada em GB)
//! via Windows PDH (`PdhAddEnglishCounterW`) + `sysinfo`.
//!
//! Funciona 100% fora do processo do jogo (zero injeção de DLL, seguro para qualquer anti-cheat):
//! - Enriquece sessões normais do PresentMon com `cpu_avg_pct` e `vram_max_gb` reais.
//! - Serve de fallback automático completo quando um anti-cheat bloqueia a leitura de FPS do PresentMon.

use crate::hw_sensors::NativeHwSensors;
use crate::metrics::Metrics;
use crate::shared_mem;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use sysinfo::{CpuRefreshKind, RefreshKind, System};

const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_MORE_DATA: u32 = 0x8000_07D2;
const ERROR_SUCCESS: u32 = 0;

/// Duração mínima (s) e amostras mínimas para aceitar uma sessão de fallback anti-cheat.
pub const MIN_FALLBACK_DURATION_S: f64 = 15.0;
pub const MIN_FALLBACK_SAMPLES: usize = 5;

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValue {
    c_status: u32,
    _pad: u32,
    double_value: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValueItemW {
    sz_name: *mut u16,
    fmt_value: PdhFmtCounterValue,
}

#[link(name = "pdh")]
unsafe extern "system" {
    fn PdhOpenQueryW(sz_data_source: *const u16, dw_user_data: usize, ph_query: *mut isize) -> u32;
    fn PdhAddEnglishCounterW(
        h_query: isize,
        sz_full_counter_path: *const u16,
        dw_user_data: usize,
        ph_counter: *mut isize,
    ) -> u32;
    fn PdhCollectQueryData(h_query: isize) -> u32;
    fn PdhGetFormattedCounterArrayW(
        h_counter: isize,
        dw_format: u32,
        lpdw_buffer_size: *mut u32,
        lpdw_item_count: *mut u32,
        item_buffer: *mut PdhFmtCounterValueItemW,
    ) -> u32;
    fn PdhGetFormattedCounterValue(
        h_counter: isize,
        dw_format: u32,
        lpdw_type: *mut u32,
        p_value: *mut PdhFmtCounterValue,
    ) -> u32;
    fn PdhCloseQuery(h_query: isize) -> u32;
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct PdhGpuMonitor {
    query: isize,
    gpu_3d: isize,
    vram_ded: isize,
    cpu_freq: isize,
    cpu_perf: isize,
}

impl PdhGpuMonitor {
    fn open() -> Option<Self> {
        unsafe {
            let mut query: isize = 0;
            if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != ERROR_SUCCESS || query == 0 {
                return None;
            }
            let mut gpu_3d: isize = 0;
            let p_gpu = wide_null("\\GPU Engine(*engtype_3D)\\Utilization Percentage");
            let rc_gpu = PdhAddEnglishCounterW(query, p_gpu.as_ptr(), 0, &mut gpu_3d);

            let mut vram_ded: isize = 0;
            let p_vram = wide_null("\\GPU Adapter Memory(*)\\Dedicated Usage");
            let rc_vram = PdhAddEnglishCounterW(query, p_vram.as_ptr(), 0, &mut vram_ded);

            let mut cpu_freq: isize = 0;
            let p_cfreq = wide_null("\\Processor Information(_Total)\\Processor Frequency");
            let rc_cfreq = PdhAddEnglishCounterW(query, p_cfreq.as_ptr(), 0, &mut cpu_freq);

            let mut cpu_perf: isize = 0;
            let p_cperf = wide_null("\\Processor Information(_Total)\\% Processor Performance");
            let rc_cperf = PdhAddEnglishCounterW(query, p_cperf.as_ptr(), 0, &mut cpu_perf);

            if rc_gpu != ERROR_SUCCESS && rc_vram != ERROR_SUCCESS && rc_cfreq != ERROR_SUCCESS {
                let _ = PdhCloseQuery(query);
                return None;
            }
            // Primeira coleta (baseline necessária para contadores de taxa como Utilization %)
            let _ = PdhCollectQueryData(query);
            Some(Self {
                query,
                gpu_3d: if rc_gpu == ERROR_SUCCESS { gpu_3d } else { 0 },
                vram_ded: if rc_vram == ERROR_SUCCESS { vram_ded } else { 0 },
                cpu_freq: if rc_cfreq == ERROR_SUCCESS { cpu_freq } else { 0 },
                cpu_perf: if rc_cperf == ERROR_SUCCESS { cpu_perf } else { 0 },
            })
        }
    }

    fn read_single_value(counter: isize) -> Option<f64> {
        if counter == 0 {
            return None;
        }
        unsafe {
            let mut val = PdhFmtCounterValue { c_status: 0, _pad: 0, double_value: 0.0 };
            let rc = PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, std::ptr::null_mut(), &mut val);
            if rc == ERROR_SUCCESS && val.c_status <= 1 && val.double_value.is_finite() {
                Some(val.double_value)
            } else {
                None
            }
        }
    }

    fn read_array_values(counter: isize) -> Vec<f64> {
        if counter == 0 {
            return Vec::new();
        }
        unsafe {
            let mut buf_size: u32 = 0;
            let mut item_count: u32 = 0;
            let rc = PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                std::ptr::null_mut(),
            );
            if rc != PDH_MORE_DATA || buf_size == 0 || item_count == 0 {
                return Vec::new();
            }
            // Alinha o buffer em blocos de 8 bytes (alinhamento de PdhFmtCounterValueItemW)
            let words = (buf_size as usize).div_ceil(8);
            let mut raw = vec![0u64; words];
            let ptr = raw.as_mut_ptr() as *mut PdhFmtCounterValueItemW;
            let rc2 = PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                ptr,
            );
            if rc2 != ERROR_SUCCESS {
                return Vec::new();
            }
            let slice = std::slice::from_raw_parts(ptr, item_count as usize);
            slice
                .iter()
                .filter(|it| it.fmt_value.c_status <= 1 && it.fmt_value.double_value.is_finite())
                .map(|it| it.fmt_value.double_value)
                .collect()
        }
    }

    /// Retorna `(gpu_3d_pct, vram_dedicated_gb, cpu_clock_mhz)` para o instante atual.
    fn sample(&self) -> (Option<f64>, Option<f64>, Option<u32>) {
        unsafe {
            if PdhCollectQueryData(self.query) != ERROR_SUCCESS {
                return (None, None, None);
            }
        }
        let gpu_vals = Self::read_array_values(self.gpu_3d);
        let gpu_pct = (!gpu_vals.is_empty()).then(|| {
            let sum: f64 = gpu_vals.iter().copied().filter(|v| *v >= 0.0).sum();
            sum.clamp(0.0, 100.0)
        });

        let vram_vals = Self::read_array_values(self.vram_ded);
        let vram_gb = vram_vals
            .into_iter()
            .filter(|v| *v > 0.0)
            .reduce(f64::max)
            .map(|bytes| bytes / 1_073_741_824.0);

        let cpu_clock_mhz = Self::read_single_value(self.cpu_freq).and_then(|base| {
            if base < 200.0 {
                return None;
            }
            let eff = match Self::read_single_value(self.cpu_perf) {
                Some(pct) if (5.0..=300.0).contains(&pct) => base * (pct / 100.0),
                _ => base,
            };
            let mhz = eff.round() as u32;
            (200..=9000).contains(&mhz).then_some(mhz)
        });

        (gpu_pct, vram_gb, cpu_clock_mhz)
    }
}

impl Drop for PdhGpuMonitor {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SysSample {
    pub gpu_pct: Option<f64>,
    pub cpu_pct: f64,
    pub vram_gb: Option<f64>,
    pub gpu_temp_c: Option<f64>,
    pub gpu_clock_mhz: Option<u32>,
    pub gpu_power_w: Option<f64>,
    pub gpu_fan_pct: Option<u32>,
    pub cpu_temp_c: Option<f64>,
    pub cpu_clock_mhz: Option<u32>,
    pub cpu_power_w: Option<f64>,
    pub ram_used_gb: Option<f64>,
    pub ram_total_gb: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct SysSummary {
    pub samples: usize,
    pub duration_s: f64,
    pub gpu_avg_pct: Option<f64>,
    pub cpu_avg_pct: Option<f64>,
    pub vram_max_gb: Option<f64>,
    pub gpu_timeline: Vec<f64>,
}

impl SysSummary {
    pub fn from_samples(samples: &[SysSample], duration_s: f64) -> Self {
        if samples.is_empty() {
            return Self::default();
        }
        let n = samples.len();
        let cpu_avg = samples.iter().map(|s| s.cpu_pct).sum::<f64>() / n as f64;

        let gpu_vals: Vec<f64> = samples.iter().filter_map(|s| s.gpu_pct).collect();
        let gpu_avg = (!gpu_vals.is_empty()).then(|| gpu_vals.iter().sum::<f64>() / gpu_vals.len() as f64);

        let vram_max = samples
            .iter()
            .filter_map(|s| s.vram_gb)
            .reduce(f64::max);

        let mut timeline: Vec<f64> = if !gpu_vals.is_empty() {
            gpu_vals.into_iter().map(round1).collect()
        } else {
            samples.iter().map(|s| round1(s.cpu_pct)).collect()
        };
        if timeline.len() > 600 {
            let step = timeline.len().div_ceil(600);
            timeline = timeline
                .chunks(step)
                .map(|c| round1(c.iter().sum::<f64>() / c.len() as f64))
                .collect();
        }

        Self {
            samples: n,
            duration_s: round1(duration_s),
            gpu_avg_pct: gpu_avg.map(round1),
            cpu_avg_pct: Some(round1(cpu_avg)),
            vram_max_gb: vram_max.map(round2),
            gpu_timeline: timeline,
        }
    }

    /// Converte o resumo de sistema em `Metrics` no modo anti-cheat seguro (`avg_fps == 0.0`).
    pub fn into_fallback_metrics(self) -> Result<Metrics, String> {
        if self.samples < MIN_FALLBACK_SAMPLES || self.duration_s < MIN_FALLBACK_DURATION_S {
            return Err(format!(
                "Sessão muito curta ({:.0}s / {} amostras) — descartada",
                self.duration_s, self.samples
            ));
        }
        let gpu = self.gpu_avg_pct.unwrap_or(0.0);
        let cpu = self.cpu_avg_pct.unwrap_or(0.0);
        let bottleneck = if gpu >= 85.0 {
            "GPU"
        } else if gpu < 65.0 && cpu >= 75.0 {
            "CPU"
        } else {
            "Equilibrado"
        }
        .to_string();

        Ok(Metrics {
            frames: self.samples,
            duration_s: self.duration_s,
            avg_fps: 0.0,
            gameplay_avg_fps: None,
            min_fps: None,
            max_fps: None,
            low1_fps: 0.0,
            low01_fps: 0.0,
            avg_frametime_ms: 0.0,
            p99_frametime_ms: 0.0,
            stutters: 0,
            bottleneck,
            gpu_busy_pct: Some(round1(gpu)),
            cpu_avg_pct: self.cpu_avg_pct,
            vram_max_gb: self.vram_max_gb,
            timeline: self.gpu_timeline,
        })
    }
}

pub struct SysSampler {
    stop: Arc<AtomicBool>,
    latest: Arc<Mutex<Option<SysSample>>>,
    handle: Option<JoinHandle<SysSummary>>,
}

impl SysSampler {
    pub fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let latest = Arc::new(Mutex::new(None));
        let latest_bg = latest.clone();
        let handle = thread::spawn(move || {
            let started = Instant::now();
            let mut sys = System::new_with_specifics(
                RefreshKind::nothing().with_cpu(CpuRefreshKind::nothing().with_usage()),
            )
            .ok();
            if let Some(s) = sys.as_mut() {
                s.refresh_cpu_usage();
            }
            let mut pdh = PdhGpuMonitor::open();
            let hw = NativeHwSensors::open();
            let mut samples: Vec<SysSample> = Vec::with_capacity(256);
            let mut ticks: u32 = 0;

            while !stop_flag.load(Ordering::Relaxed) {
                // Dorme 1s em fatias curtas de 200ms para responder rápido ao overlay e ao encerramento
                for _ in 0..5 {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(200));
                }
                if stop_flag.load(Ordering::Relaxed) && !samples.is_empty() {
                    break;
                }
                ticks += 1;
                // A cada 30 amostras (~30s), reabre o query PDH para capturar novos contextos 3D criados após o início
                if ticks % 30 == 0 {
                    if let Some(fresh) = PdhGpuMonitor::open() {
                        pdh = Some(fresh);
                        thread::sleep(Duration::from_millis(250));
                    }
                }
                let cpu_pct = sys
                    .as_mut()
                    .map(|s| {
                        s.refresh_cpu_usage();
                        (s.global_cpu_usage() as f64).clamp(0.0, 100.0)
                    })
                    .unwrap_or(0.0);
                let (pdh_gpu, pdh_vram, pdh_cpu_clk) = pdh.as_ref().map(|p| p.sample()).unwrap_or((None, None, None));
                let native = hw.sample();
                let ab = shared_mem::read_afterburner();

                let sample = SysSample {
                    gpu_pct: pdh_gpu
                        .or(native.gpu_load_pct)
                        .or_else(|| ab.and_then(|a| a.gpu_load_pct)),
                    cpu_pct: ab
                        .and_then(|a| a.cpu_load_pct)
                        .filter(|&v| cpu_pct <= 0.1 && v > 0.0)
                        .unwrap_or(cpu_pct),
                    vram_gb: pdh_vram.or_else(|| ab.and_then(|a| a.vram_gb)),
                    gpu_temp_c: native.gpu_temp_c.or_else(|| ab.and_then(|a| a.gpu_temp_c)),
                    gpu_clock_mhz: native.gpu_clock_mhz.or_else(|| ab.and_then(|a| a.gpu_clock_mhz)),
                    gpu_power_w: native.gpu_power_w.or_else(|| ab.and_then(|a| a.gpu_power_w)),
                    gpu_fan_pct: native.gpu_fan_pct.or_else(|| ab.and_then(|a| a.gpu_fan_pct)),
                    cpu_temp_c: native.cpu_temp_c.or_else(|| ab.and_then(|a| a.cpu_temp_c)),
                    cpu_clock_mhz: native
                        .cpu_clock_mhz
                        .or(pdh_cpu_clk)
                        .or_else(|| ab.and_then(|a| a.cpu_clock_mhz)),
                    cpu_power_w: native.cpu_power_w.or_else(|| ab.and_then(|a| a.cpu_power_w)),
                    ram_used_gb: native.ram_used_gb.or_else(|| ab.and_then(|a| a.ram_used_gb)),
                    ram_total_gb: native.ram_total_gb,
                };
                if let Ok(mut guard) = latest_bg.lock() {
                    *guard = Some(sample);
                }
                samples.push(sample);
            }

            SysSummary::from_samples(&samples, started.elapsed().as_secs_f64())
        });
        Self { stop, latest, handle: Some(handle) }
    }

    pub fn latest(&self) -> Option<SysSample> {
        self.latest.lock().ok().and_then(|g| *g)
    }

    pub fn stop(mut self) -> SysSummary {
        self.stop.store(true, Ordering::Relaxed);
        self.handle
            .take()
            .and_then(|h| h.join().ok())
            .unwrap_or_default()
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

    #[test]
    fn pdh_struct_sizes_match_win64() {
        assert_eq!(std::mem::size_of::<PdhFmtCounterValue>(), 16);
        assert_eq!(std::mem::size_of::<PdhFmtCounterValueItemW>(), 24);
    }

    #[test]
    fn pdh_english_counters_sample_real_gpu_and_vram() {
        let mon = PdhGpuMonitor::open().expect("PdhAddEnglishCounterW deve abrir contadores de GPU");
        thread::sleep(Duration::from_millis(350));
        let (gpu, vram, cpu_clk) = mon.sample();
        println!("PDH real sample: gpu={gpu:?}% vram={vram:?} GB cpu_clk={cpu_clk:?} MHz");
        assert!(vram.unwrap_or(0.0) > 0.0, "VRAM dedicada deve ser > 0 GB");
        if let Some(g) = gpu {
            assert!((0.0..=100.0).contains(&g));
        }
    }

    #[test]
    fn fallback_metrics_compute_bottleneck_and_timeline() {
        let samples: Vec<SysSample> = (0..10)
            .map(|i| SysSample {
                gpu_pct: Some(60.0 + i as f64),
                cpu_pct: 72.0,
                vram_gb: Some(7.1 + i as f64 * 0.05),
                ..Default::default()
            })
            .collect();
        let sum = SysSummary::from_samples(&samples, 25.0);
        let m = sum.into_fallback_metrics().unwrap();
        assert_eq!(m.avg_fps, 0.0);
        assert_eq!(m.frames, 10);
        assert_eq!(m.bottleneck, "Equilibrado");
        assert!((m.gpu_busy_pct.unwrap() - 64.5).abs() < 0.1);
        assert!((m.cpu_avg_pct.unwrap() - 72.0).abs() < 0.1);
        assert!((m.vram_max_gb.unwrap() - 7.55).abs() < 0.02);
        assert_eq!(m.timeline.len(), 10);
    }
}
