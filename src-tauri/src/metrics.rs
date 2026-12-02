//! Parsing de CSV do PresentMon (v2 e v1) e cálculo das métricas de desempenho.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Metrics {
    pub frames: usize,
    pub duration_s: f64,
    pub avg_fps: f64,
    /// Média real in-game (exclui picos de tela de carregamento e menus 2D)
    #[serde(default)]
    pub gameplay_avg_fps: Option<f64>,
    #[serde(default)]
    pub min_fps: Option<f64>,
    #[serde(default)]
    pub max_fps: Option<f64>,
    pub low1_fps: f64,
    pub low01_fps: f64,
    pub avg_frametime_ms: f64,
    pub p99_frametime_ms: f64,
    pub stutters: usize,
    /// "GPU", "CPU" ou "Indefinido"
    pub bottleneck: String,
    /// % médio do frame em que a GPU esteve ocupada (0-100), quando disponível
    pub gpu_busy_pct: Option<f64>,
    /// % médio de uso de CPU (usado em sessões de monitoramento de sistema/anti-cheat)
    #[serde(default)]
    pub cpu_avg_pct: Option<f64>,
    /// Pico de VRAM usada em GB, quando disponível
    #[serde(default)]
    pub vram_max_gb: Option<f64>,
    /// FPS médio por segundo (ou % GPU quando `avg_fps == 0`)
    pub timeline: Vec<f64>,
}

struct Frame {
    ft: f64,
    gpu_busy: Option<f64>,
}

fn col(header: &[&str], names: &[&str]) -> Option<usize> {
    names
        .iter()
        .find_map(|n| header.iter().position(|h| h.trim().eq_ignore_ascii_case(n)))
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((p / 100.0) * (sorted.len() - 1) as f64).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

pub fn from_reader<R: Read>(reader: R) -> Result<Metrics, String> {
    let mut lines = BufReader::new(reader).lines();
    let header_line = lines
        .next()
        .ok_or("CSV vazio")?
        .map_err(|e| e.to_string())?;
    let header: Vec<&str> = header_line.split(',').collect();
    let i_ft = col(&header, &["FrameTime", "MsBetweenPresents"])
        .ok_or("Coluna FrameTime/MsBetweenPresents não encontrada")?;
    let i_gpu = col(&header, &["GPUBusy", "MsGPUActive"]);
    let i_swap = col(&header, &["SwapChainAddress"]);

    // Agrupa por swapchain e fica com a que tem mais frames (a janela principal do jogo)
    let mut chains: HashMap<String, Vec<Frame>> = HashMap::new();
    for line in lines.map_while(Result::ok) {
        let f: Vec<&str> = line.split(',').collect();
        let Some(ft) = f.get(i_ft).and_then(|v| v.trim().parse::<f64>().ok()) else {
            continue;
        };
        if !(ft > 0.0 && ft < 5000.0) {
            continue;
        }
        let gpu_busy = i_gpu
            .and_then(|i| f.get(i))
            .and_then(|v| v.trim().parse::<f64>().ok());
        let key = i_swap
            .and_then(|i| f.get(i))
            .map(|s| s.to_string())
            .unwrap_or_default();
        chains.entry(key).or_default().push(Frame { ft, gpu_busy });
    }
    let frames = chains
        .into_values()
        .max_by_key(|v| v.len())
        .ok_or("Nenhum frame válido no CSV")?;
    Ok(compute(&frames))
}

/// Calcula média, mínimo e máximo reais de gameplay (filtrando telas de loading e picos de menu 2D).
fn gameplay_stats_from_timeline(timeline: &[f64]) -> (Option<f64>, Option<f64>, Option<f64>) {
    let core = if timeline.len() >= 5 {
        &timeline[1..timeline.len() - 1]
    } else {
        timeline
    };
    let mut pos: Vec<f64> = core.iter().copied().filter(|v| *v > 0.0).collect();
    if pos.is_empty() {
        return (None, None, None);
    }
    pos.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = percentile(&pos, 50.0);
    let ceiling = (med * 1.85).max(med + 25.0);
    let floor = if med >= 15.0 { (med * 0.25).min(8.0) } else { 0.0 };

    let filtered: Vec<f64> = core
        .iter()
        .copied()
        .filter(|&v| v > floor && v <= ceiling)
        .collect();
    let sample = if filtered.len() >= 3 { &filtered } else { &pos };
    let avg = round1(sample.iter().sum::<f64>() / sample.len() as f64);
    let min = sample.iter().copied().reduce(f64::min).map(round1);
    let max = sample.iter().copied().reduce(f64::max).map(round1);
    (Some(avg), min, max)
}

fn compute(frames: &[Frame]) -> Metrics {
    let n = frames.len();
    let total_ms: f64 = frames.iter().map(|f| f.ft).sum();
    let mut sorted: Vec<f64> = frames.iter().map(|f| f.ft).collect();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = percentile(&sorted, 50.0);
    let p99 = percentile(&sorted, 99.0);
    let p999 = percentile(&sorted, 99.9);

    // Stutter: frame > 2,5x a mediana e acima de 25 ms
    let stutters = frames
        .iter()
        .filter(|f| f.ft > median * 2.5 && f.ft > 25.0)
        .count();

    // GPU busy médio relativo ao frametime
    let (mut gb_sum, mut ft_sum) = (0.0, 0.0);
    for f in frames {
        if let Some(g) = f.gpu_busy {
            gb_sum += g;
            ft_sum += f.ft;
        }
    }
    let gpu_busy_pct = (ft_sum > 0.0).then(|| (gb_sum / ft_sum * 100.0).min(100.0));
    let bottleneck = match gpu_busy_pct {
        Some(p) if p >= 85.0 => "GPU",
        Some(_) => "CPU",
        None => "Indefinido",
    }
    .to_string();

    // Linha do tempo: FPS por segundo
    let mut timeline = Vec::new();
    let (mut acc_ms, mut acc_n) = (0.0, 0usize);
    for f in frames {
        acc_ms += f.ft;
        acc_n += 1;
        if acc_ms >= 1000.0 {
            timeline.push(round1(acc_n as f64 * 1000.0 / acc_ms));
            acc_ms = 0.0;
            acc_n = 0;
        }
    }
    // Estatísticas reais in-game por janela de 1s (ignora telas de loading e picos de menu 2D)
    let (gameplay_avg_fps, min_fps, max_fps) = gameplay_stats_from_timeline(&timeline);

    // Limita a ~600 pontos para gráficos leves
    if timeline.len() > 600 {
        let step = timeline.len().div_ceil(600);
        timeline = timeline
            .chunks(step)
            .map(|c| round1(c.iter().sum::<f64>() / c.len() as f64))
            .collect();
    }

    Metrics {
        frames: n,
        duration_s: round1(total_ms / 1000.0),
        avg_fps: round1(n as f64 * 1000.0 / total_ms),
        gameplay_avg_fps,
        min_fps,
        max_fps,
        low1_fps: round1(1000.0 / p99),
        low01_fps: round1(1000.0 / p999),
        avg_frametime_ms: round2(total_ms / n as f64),
        p99_frametime_ms: round2(p99),
        stutters,
        bottleneck,
        gpu_busy_pct: gpu_busy_pct.map(round1),
        cpu_avg_pct: None,
        vram_max_gb: None,
        timeline,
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
    fn parses_v2_csv() {
        let mut csv = String::from("Application,ProcessID,SwapChainAddress,FrameTime,GPUBusy\n");
        for _ in 0..1000 {
            csv.push_str("g.exe,1,0xA,10.0,9.5\n");
        }
        csv.push_str("g.exe,1,0xA,60.0,9.5\n"); // stutter
        let m = from_reader(csv.as_bytes()).unwrap();
        assert_eq!(m.frames, 1001);
        assert_eq!(m.stutters, 1);
        assert!((m.avg_fps - 99.5).abs() < 0.2);
        assert!(m.min_fps.is_some() && m.max_fps.is_some());
        assert_eq!(m.bottleneck, "GPU");
    }

    #[test]
    fn parses_v1_csv_and_picks_main_swapchain() {
        let mut csv = String::from("Application,SwapChainAddress,MsBetweenPresents\n");
        for _ in 0..500 {
            csv.push_str("g.exe,0xMAIN,16.6667\n");
        }
        for _ in 0..10 {
            csv.push_str("g.exe,0xOVERLAY,100\n");
        }
        let m = from_reader(csv.as_bytes()).unwrap();
        assert_eq!(m.frames, 500);
        assert!((m.avg_fps - 60.0).abs() < 0.1);
        assert_eq!(m.bottleneck, "Indefinido");
    }

    #[test]
    fn filters_menu_and_loading_spikes_for_ingame_fps() {
        let mut tl = vec![1.7, 275.6, 394.3, 439.9, 185.2];
        tl.extend([26.8, 27.5, 28.0, 32.6, 37.9, 39.5, 31.5, 29.0, 33.1, 31.2]);
        let (avg, min, max) = gameplay_stats_from_timeline(&tl);
        assert_eq!(min, Some(26.8));
        assert_eq!(max, Some(39.5));
        assert!(avg.unwrap() > 30.0 && avg.unwrap() < 34.0);
    }

    /// Valida contra CSV real (defina VONRYX_REAL_CSV para rodar).
    #[test]
    fn real_csv_if_available() {
        if let Ok(p) = std::env::var("VONRYX_REAL_CSV") {
            let m = from_reader(std::fs::File::open(p).unwrap()).unwrap();
            println!("{m:#?}", m = Metrics { timeline: vec![], ..m });
        }
    }
}
