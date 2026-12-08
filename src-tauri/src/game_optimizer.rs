//! Otimizador por jogo com 1 clique: lê os arquivos reais de configuração do jogo,
//! calcula o preset ideal para o hardware do PC (GPU, VRAM, CPU, Hz), mostra o diff
//! exato antes de mexer, salva backup byte-a-byte e permite reverter ao estado original.

use crate::diagnostics::{Diagnosis, Hardware};
use crate::games::Game;
use crate::store::{self, Session};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use winreg::enums::*;
use winreg::RegKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Recommended,
    Fps,
    Quality,
}

impl Preset {
    pub fn parse(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "fps" | "competitive" | "max_fps" => Self::Fps,
            "quality" | "ultra" | "qualidade" => Self::Quality,
            _ => Self::Recommended,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Recommended => "recommended",
            Self::Fps => "fps",
            Self::Quality => "quality",
        }
    }
    pub fn label_pt(&self) -> &'static str {
        match self {
            Self::Recommended => "Equilibrado",
            Self::Fps => "Máximo FPS",
            Self::Quality => "Qualidade",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SettingDiff {
    pub key: String,
    pub label: String,
    pub current: String,
    pub target: String,
    pub reason: String,
    pub changed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct GameOptimizationPlan {
    pub game_id: String,
    pub preset: String,
    pub supported: bool,
    pub config_found: bool,
    pub config_path: Option<String>,
    pub profile_name: String,
    pub summary: String,
    pub changes: Vec<SettingDiff>,
    pub pending_changes: usize,
    pub has_backup: bool,
    pub applied_preset: Option<String>,
    pub applied_at: Option<String>,
    /// Melhor perfil inicial calculado especificamente para este jogo + hardware (+ histórico medido).
    pub recommended_preset: String,
    /// Motivo amigável e direto explicando por que essa é a melhor opção para este jogo.
    pub recommended_reason: String,
    pub telemetry_tips: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GameOptimizeOutcome {
    pub plan: GameOptimizationPlan,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct OptimizedGameProfile {
    pub game_id: String,
    pub preset: String,
    pub applied_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameBackupMeta {
    pub game_id: String,
    pub game_name: String,
    pub applied_preset: String,
    pub applied_at: String,
    pub files: Vec<FileBackupEntry>,
    pub reg_entries: Vec<RegBackupEntry>,
    /// Entradas de texto no Registro HKCU (Preferência de GPU do Windows / Compatibilidade DPI).
    #[serde(default)]
    pub reg_str_entries: Vec<RegStrBackupEntry>,
    /// Indica se o boost de runtime (prioridade CPU / timer 1ms / energia) foi alterado.
    #[serde(default)]
    pub had_runtime_boost: bool,
    #[serde(default)]
    pub prev_runtime_boost: Option<GameRuntimeBoost>,
    /// Rótulo automático para a próxima sessão medida após otimizar (ex.: "Depois · Recomendado").
    #[serde(default)]
    pub pending_after_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileBackupEntry {
    pub original_path: String,
    pub backup_filename: String,
    pub existed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegBackupEntry {
    pub path: String,
    pub name: String,
    pub previous: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegStrBackupEntry {
    pub path: String,
    pub name: String,
    pub previous: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct GameRuntimeBoost {
    #[serde(default)]
    pub cpu_priority: String,
    #[serde(default)]
    pub timer_resolution: String,
    #[serde(default)]
    pub power_boost: String,
}

#[derive(Debug, Clone)]
struct HwProfile {
    vendor: String,
    gpu_name: String,
    vram_gb: f64,
    threads: u64,
    refresh_hz: u32,
}

impl HwProfile {
    fn from_diag(diag: Option<&Diagnosis>) -> Self {
        let Some(hw) = diag.map(|d| &d.hardware) else {
            return Self {
                vendor: "AMD".into(),
                gpu_name: "GPU".into(),
                vram_gb: 8.0,
                threads: 12,
                refresh_hz: 144,
            };
        };
        Self::from_hw(hw)
    }

    fn from_hw(hw: &Hardware) -> Self {
        let g = hw.gpus.first();
        let refresh = g
            .map(|g| g.max_refresh_hz.max(g.refresh_hz))
            .filter(|&hz| hz >= 60 && hz <= 540)
            .unwrap_or(144) as u32;
        Self {
            vendor: g.map(|g| g.vendor.clone()).unwrap_or_else(|| "AMD".into()),
            gpu_name: g.map(|g| g.name.clone()).unwrap_or_else(|| "GPU".into()),
            vram_gb: g.map(|g| g.vram_mb as f64 / 1024.0).unwrap_or(8.0),
            threads: hw.cpu.threads.max(hw.cpu.cores).max(4),
            refresh_hz: refresh,
        }
    }

    fn is_amd(&self) -> bool {
        self.vendor.eq_ignore_ascii_case("AMD")
    }
    fn is_nvidia(&self) -> bool {
        self.vendor.eq_ignore_ascii_case("NVIDIA")
    }
    fn is_intel(&self) -> bool {
        self.vendor.eq_ignore_ascii_case("Intel")
    }
    fn high_vram(&self) -> bool {
        self.vram_gb >= 11.5
    }
    /// GPUs integradas (Intel UHD/HD/Iris, AMD Radeon Graphics iGPU) ou dedicadas com pouca VRAM (< 5,5 GB).
    fn is_integrated_or_low_end(&self) -> bool {
        let g = self.gpu_name.to_lowercase();
        let igpu = g.contains("uhd graphics")
            || g.contains("hd graphics")
            || g.contains("iris")
            || g.contains("vega 8")
            || g.contains("vega 7")
            || g.contains("vega 6")
            || g.contains("vega 3")
            || g == "amd radeon(tm) graphics"
            || g == "amd radeon graphics";
        igpu || self.vram_gb < 5.5
    }
    /// Frame Generation só traz ganho real em GPUs dedicadas com >= 6 GB VRAM; em iGPU/baixa VRAM gera câmera lenta.
    fn supports_frame_gen(&self) -> bool {
        !self.is_integrated_or_low_end() && self.vram_gb >= 6.0
    }
    fn frostbite_threads(&self) -> u64 {
        // Sweet-spot comprovado em Frostbite (ex.: 8C/16T -> 12 threads, evita saturação de 100% na CPU)
        if self.threads >= 16 {
            (self.threads * 3 / 4).clamp(8, 16)
        } else if self.threads >= 8 {
            self.threads.saturating_sub(2).max(6)
        } else {
            self.threads.max(4)
        }
    }
}

// ---------- Formatos de configuração ----------

#[derive(Debug, Clone)]
enum TargetFormat {
    IniSection,
    XmlValueAttr,
    XmlTextTag,
    XmlCrimsonDesert,
    SpaceKv,
    QuotedSpaceKv,
    ValveKv,
    JsonCyberpunk,
    LuaTableCfg,
    ColonKv,
    RegistryHkcu(String),
    WindowsGameBoost { exe_path: Option<String> },
}

#[derive(Debug, Clone)]
struct Rule {
    section: &'static str,
    key: &'static str,
    label: &'static str,
    target_raw: String,
    target_display: String,
    reason: &'static str,
    /// Mapeia valor bruto do arquivo para texto amigável
    display_kind: DisplayKind,
    /// Arquivo secundário opcional (ex.: user.cfg do BF6)
    secondary_file: bool,
    /// Valor implícito do motor quando a chave é omitida no arquivo salvo (ex.: CDO default na Unreal Engine).
    implicit_default: Option<&'static str>,
}

impl Rule {
    fn with_default(mut self, def: &'static str) -> Self {
        self.implicit_default = Some(def);
        self
    }
}

#[derive(Debug, Clone, Copy)]
enum DisplayKind {
    Raw,
    QuotedRaw,
    Hz,
    OnOff01,
    OnOffBool,
    OnOffText,
    Tier04,
    Tier05,
    DfTier05,
    Tier03,
    FloatPct,
    GtaUpscaler,
    GtaFrameGen,
    GtaFsrQual,
    BfUpscaleQual,
    W3AaMode,
    W3Fsr2,
    W3Dlss,
    W3HairWorks,
    D4Fsr,
    CdUpscaleScale,
    CdPreset,
    AcMirageUpscale,
    ZeldaAa,
    ZeldaFg,
    McFps,
    McParticles,
    McClouds,
    GpuPref,
    FsoMode,
    CpuPriority,
    TimerRes,
    PowerBoost,
}

fn format_raw(raw: Option<&str>, kind: DisplayKind) -> String {
    let Some(v) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return "Padrão".into();
    };
    let vl = v.to_lowercase();
    match kind {
        DisplayKind::Raw => v.to_string(),
        DisplayKind::QuotedRaw => v.trim_matches('"').to_string(),
        DisplayKind::Hz => {
            if let Ok(f) = v.parse::<f64>() {
                format!("{} Hz", f.round() as i64)
            } else {
                format!("{v} Hz")
            }
        }
        DisplayKind::OnOff01 => match v {
            "0" => "Desligado".into(),
            "1" => "Ligado".into(),
            "2" => "Ligado (Boost)".into(),
            _ => v.to_string(),
        },
        DisplayKind::OnOffBool => match vl.as_str() {
            "true" | "1" => "Ligado".into(),
            "false" | "0" => "Desligado".into(),
            _ => v.to_string(),
        },
        DisplayKind::OnOffText => match vl.as_str() {
            "off" | "false" | "0" => "Desligado".into(),
            "on" | "true" | "1" => "Ligado".into(),
            _ => v.to_string(),
        },
        DisplayKind::Tier03 => match v {
            "0" => "Baixo".into(),
            "1" => "Médio".into(),
            "2" => "Alto".into(),
            "3" => "Ultra".into(),
            _ => v.to_string(),
        },
        DisplayKind::Tier04 => match v {
            "0" => "Desligado / Mínimo".into(),
            "1" => "Baixo".into(),
            "2" => "Médio".into(),
            "3" => "Alto".into(),
            "4" => "Ultra".into(),
            _ => v.to_string(),
        },
        DisplayKind::Tier05 => match v {
            "0" => "Baixo".into(),
            "1" => "Baixo".into(),
            "2" => "Médio".into(),
            "3" => "Alto".into(),
            "4" => "Muito Alto".into(),
            "5" => "Ultra".into(),
            _ => v.to_string(),
        },
        DisplayKind::DfTier05 => match v {
            "0" => "Baixo".into(),
            "1" => "Médio".into(),
            "2" => "Alto".into(),
            "3" => "Ultra".into(),
            "4" => "Extremo".into(),
            "5" => "Máximo".into(),
            _ => v.to_string(),
        },
        DisplayKind::FloatPct => v
            .parse::<f64>()
            .map(|f| if f <= 0.01 { "Desligado".into() } else { format!("{:.0}%", if f <= 1.0 { f * 100.0 } else { f }) })
            .unwrap_or_else(|_| v.to_string()),
        DisplayKind::GtaUpscaler => match v {
            "0" => "Nativo".into(),
            "1" => "FSR 1".into(),
            "2" => "DLSS".into(),
            "3" => "FSR 3".into(),
            _ => v.to_string(),
        },
        DisplayKind::GtaFrameGen => match v {
            "0" => "Desligado".into(),
            "1" => "DLSS FG".into(),
            "2" => "FSR 3 FG".into(),
            _ => v.to_string(),
        },
        DisplayKind::GtaFsrQual => match v {
            "0" => "Desempenho Ultra".into(),
            "1" => "Desempenho".into(),
            "2" => "Equilibrado".into(),
            "3" => "Qualidade".into(),
            "4" => "Nativo AA".into(),
            _ => v.to_string(),
        },
        DisplayKind::BfUpscaleQual => match v {
            "0" => "Nativo AA".into(),
            "1" => "Qualidade".into(),
            "2" => "Equilibrado".into(),
            "3" => "Desempenho".into(),
            _ => v.to_string(),
        },
        DisplayKind::W3AaMode => match v {
            "0" => "Desligado".into(),
            "1" => "FXAA".into(),
            "5" => "AMD FSR 2".into(),
            "6" => "NVIDIA DLSS".into(),
            "7" => "Intel XeSS".into(),
            _ => v.to_string(),
        },
        DisplayKind::W3Fsr2 => match v {
            "0" => "Automático".into(),
            "1" => "Nativo AA".into(),
            "2" => "Qualidade".into(),
            "3" => "Equilibrado".into(),
            "4" => "Desempenho".into(),
            "5" => "Desempenho Ultra".into(),
            _ => v.to_string(),
        },
        DisplayKind::W3Dlss => match v {
            "0" => "Automático".into(),
            "1" => "Qualidade".into(),
            "2" => "Equilibrado".into(),
            "3" => "Desempenho".into(),
            "4" => "Desempenho Ultra".into(),
            "5" => "DLAA".into(),
            _ => v.to_string(),
        },
        DisplayKind::W3HairWorks => match v {
            "0" => "Desligado".into(),
            "1" => "Só Geralt".into(),
            "2" => "Tudo".into(),
            _ => v.to_string(),
        },
        DisplayKind::D4Fsr => match v {
            "0" => "Desligado".into(),
            "1" => "Desempenho Ultra".into(),
            "2" => "Qualidade".into(),
            "3" => "Equilibrado".into(),
            "4" => "Nativo AA".into(),
            _ => v.to_string(),
        },
        DisplayKind::CdUpscaleScale => match v {
            "AA" => "Nativo AA".into(),
            "Quality" => "Qualidade".into(),
            "Balanced" => "Equilibrado".into(),
            "Performance" => "Desempenho".into(),
            _ => v.to_string(),
        },
        DisplayKind::CdPreset => {
            if v.contains("Cinematic") {
                "Cinematic".into()
            } else if v.contains("VeryHigh") {
                "Muito Alto".into()
            } else if v.contains("High") {
                "Alto".into()
            } else if v.contains("Medium") {
                "Médio".into()
            } else {
                v.to_string()
            }
        }
        DisplayKind::AcMirageUpscale => match v {
            "0" => "Nativo".into(),
            "1" => "DLSS".into(),
            "2" => "FSR 2".into(),
            "3" => "XeSS".into(),
            _ => v.to_string(),
        },
        DisplayKind::ZeldaAa => match v {
            "0" => "Desligado".into(),
            "1" => "FXAA".into(),
            "2" => "Alto".into(),
            _ => v.to_string(),
        },
        DisplayKind::ZeldaFg => match v {
            "0" => "Desligado".into(),
            "1" => "AMD FSR 3".into(),
            _ => v.to_string(),
        },
        DisplayKind::McFps => match v {
            "260" => "Ilimitado".into(),
            _ => format!("{v} FPS"),
        },
        DisplayKind::McParticles => match v {
            "0" => "Todas".into(),
            "1" => "Reduzidas".into(),
            "2" => "Mínimas".into(),
            _ => v.to_string(),
        },
        DisplayKind::McClouds => match vl.trim_matches('"') {
            "false" => "Desligadas".into(),
            "fast" => "Rápidas".into(),
            "true" => "Detalhadas".into(),
            _ => v.to_string(),
        },
        DisplayKind::GpuPref => match v {
            "1" => "Economia de energia".into(),
            "2" => "Alto desempenho".into(),
            _ => "Automático".into(),
        },
        DisplayKind::FsoMode => match v {
            "1" => "Tela cheia direta".into(),
            _ => "Padrão do Windows".into(),
        },
        DisplayKind::CpuPriority => match v {
            "high" => "Alta".into(),
            "above_normal" => "Acima do normal".into(),
            _ => "Normal".into(),
        },
        DisplayKind::TimerRes => match v {
            "1ms" => "1 ms (Baixa latência)".into(),
            _ => "Padrão".into(),
        },
        DisplayKind::PowerBoost => match v {
            "high_perf" => "Alto desempenho".into(),
            _ => "Padrão".into(),
        },
    }
}

fn values_equal(cur: Option<&str>, target: &str) -> bool {
    let Some(c) = cur.map(str::trim) else {
        return false;
    };
    if c.eq_ignore_ascii_case(target.trim()) {
        return true;
    }
    if let (Ok(a), Ok(b)) = (c.parse::<f64>(), target.trim().parse::<f64>()) {
        return (a - b).abs() < 0.001;
    }
    false
}

// ---------- Leitura e Patching por formato ----------

fn read_ini_key(text: &str, section: &str, key: &str) -> Option<String> {
    let mut cur_sec = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            cur_sec = t[1..t.len() - 1].trim().to_string();
            continue;
        }
        if !section.is_empty() && !cur_sec.eq_ignore_ascii_case(section) {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            if k.trim().eq_ignore_ascii_case(key) {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn patch_ini_key(text: &str, section: &str, key: &str, value: &str) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let mut sec_end: Option<usize> = None;
    let mut in_target = section.is_empty();

    for (idx, line) in lines.iter_mut().enumerate() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            if in_target && !section.is_empty() && sec_end.is_none() {
                sec_end = Some(idx);
            }
            let cur_sec = t[1..t.len() - 1].trim();
            in_target = cur_sec.eq_ignore_ascii_case(section);
            continue;
        }
        if in_target {
            if let Some((k, _)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    let orig_key = k.trim();
                    *line = format!("{orig_key}={value}");
                    return lines.join(eol) + eol;
                }
            }
        }
    }
    if let Some(pos) = sec_end {
        lines.insert(pos, format!("{key}={value}"));
    } else if in_target {
        lines.push(format!("{key}={value}"));
    } else {
        lines.push(format!("[{section}]"));
        lines.push(format!("{key}={value}"));
    }
    lines.join(eol) + eol
}

fn read_xml_value_attr(text: &str, tag: &str) -> Option<String> {
    let needle = format!("<{tag} ");
    for line in text.lines() {
        if let Some(pos) = line.find(&needle) {
            let rest = &line[pos + needle.len()..];
            if let Some(vpos) = rest.find("value=\"") {
                let after = &rest[vpos + 7..];
                if let Some(end) = after.find('"') {
                    return Some(after[..end].to_string());
                }
            }
        }
    }
    None
}

fn patch_xml_value_attr(text: &str, tag: &str, value: &str) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let needle = format!("<{tag} ");
    let mut replaced = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| {
            if !replaced {
                if let Some(pos) = line.find(&needle) {
                    let rest = &line[pos + needle.len()..];
                    if let Some(vpos) = rest.find("value=\"") {
                        let start = pos + needle.len() + vpos + 7;
                        if let Some(end_rel) = line[start..].find('"') {
                            replaced = true;
                            return format!("{}{value}{}", &line[..start], &line[start + end_rel..]);
                        }
                    }
                }
            }
            line.to_string()
        })
        .collect();
    if !replaced {
        // Insere antes de </graphics> se existir
        if let Some(idx) = lines.iter().position(|l| l.contains("</graphics>")) {
            lines.insert(idx, format!("    <{tag} value=\"{value}\" />"));
        }
    }
    lines.join(eol) + eol
}

fn read_crimson_xml(text: &str, name_key: &str, attr_name: &str) -> Option<String> {
    let name_needle = format!("Name=\"{name_key}\"");
    let attr_needle = format!("{attr_name}=\"");
    for line in text.lines() {
        if line.contains(&name_needle) {
            if let Some(apos) = line.find(&attr_needle) {
                let start = apos + attr_needle.len();
                if let Some(end) = line[start..].find('"') {
                    return Some(line[start..start + end].to_string());
                }
            }
        }
    }
    None
}

fn patch_crimson_xml(text: &str, name_key: &str, attr_name: &str, value: &str) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let name_needle = format!("Name=\"{name_key}\"");
    let attr_needle = format!("{attr_name}=\"");
    let lines: Vec<String> = text
        .lines()
        .map(|line| {
            if line.contains(&name_needle) {
                if let Some(apos) = line.find(&attr_needle) {
                    let start = apos + attr_needle.len();
                    if let Some(end_rel) = line[start..].find('"') {
                        return format!("{}{value}{}", &line[..start], &line[start + end_rel..]);
                    }
                }
            }
            line.to_string()
        })
        .collect();
    lines.join(eol) + eol
}

fn read_space_kv(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
            if k.eq_ignore_ascii_case(key) {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn patch_space_kv(text: &str, key: &str, value: &str) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| {
            let mut parts = line.split_whitespace();
            if let Some(k) = parts.next() {
                if k.eq_ignore_ascii_case(key) {
                    found = true;
                    return format!("{k} {value}");
                }
            }
            line.to_string()
        })
        .collect();
    if !found {
        lines.push(format!("{key} {value}"));
    }
    lines.join(eol) + eol
}

fn read_colon_kv(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let t = line.trim();
        if let Some((k, v)) = t.split_once(':') {
            if k.trim().eq_ignore_ascii_case(key) {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn patch_colon_kv(text: &str, key: &str, value: &str) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| {
            let t = line.trim();
            if let Some((k, _)) = t.split_once(':') {
                if k.trim().eq_ignore_ascii_case(key) {
                    found = true;
                    return format!("{}:{value}", k.trim());
                }
            }
            line.to_string()
        })
        .collect();
    if !found {
        lines.push(format!("{key}:{value}"));
    }
    lines.join(eol) + eol
}

fn find_minecraft_options(game: &Game) -> Option<PathBuf> {
    let mc_dir = if !game.install_dir.trim().is_empty() {
        PathBuf::from(game.install_dir.trim())
    } else {
        roaming_dir().join(".minecraft")
    };
    if !mc_dir.is_dir() {
        return None;
    }
    // Se o launcher (SKlauncher / Minecraft Launcher) tiver um perfil ativo com `gameDir` próprio
    // (ex.: instância modded como MINE_2026), otimiza diretamente o options.txt dessa instância.
    let profiles_path = mc_dir.join("launcher_profiles.json");
    if let Ok(raw) = fs::read_to_string(&profiles_path) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(sel) = v["selectedProfile"].as_str() {
                if let Some(gdir) = v["profiles"][sel]["gameDir"].as_str() {
                    let cand = PathBuf::from(gdir).join("options.txt");
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }
    }
    let root_opt = mc_dir.join("options.txt");
    root_opt.is_file().then_some(root_opt)
}

fn read_quoted_space_kv(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let t = line.trim();
        if let Some((k, rest)) = t.split_once(char::is_whitespace) {
            if k.eq_ignore_ascii_case(key) {
                return Some(rest.trim().trim_matches('"').to_string());
            }
        }
    }
    None
}

fn patch_quoted_space_kv(text: &str, key: &str, value: &str) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| {
            let t = line.trim();
            if let Some((k, _)) = t.split_once(char::is_whitespace) {
                if k.eq_ignore_ascii_case(key) {
                    found = true;
                    return format!("{k} \"{value}\"");
                }
            }
            line.to_string()
        })
        .collect();
    if !found {
        lines.push(format!("{key} \"{value}\""));
    }
    lines.join(eol) + eol
}

fn read_xml_text_tag(text: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)?;
    Some(text[start..start + end].trim().to_string())
}

fn patch_xml_text_tag(text: &str, tag: &str, value: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    if let Some(s) = text.find(&open) {
        let val_start = s + open.len();
        if let Some(end_rel) = text[val_start..].find(&close) {
            return format!("{}{value}{}", &text[..val_start], &text[val_start + end_rel..]);
        }
    }
    text.to_string()
}

fn read_valve_kv(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    for line in text.lines() {
        let t = line.trim();
        if t.to_lowercase().starts_with(&needle.to_lowercase()) {
            let rest = t[needle.len()..].trim();
            if let Some(inner) = rest.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
                return Some(inner.to_string());
            }
        }
    }
    None
}

fn patch_valve_kv(text: &str, key: &str, value: &str) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let needle_low = format!("\"{key}\"").to_lowercase();
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            if !found && trimmed.to_lowercase().starts_with(&needle_low) {
                found = true;
                let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
                return format!("{indent}\"{key}\"\t\t\"{value}\"");
            }
            line.to_string()
        })
        .collect();
    if !found {
        if let Some(pos) = lines.iter().rposition(|l| l.trim() == "}") {
            lines.insert(pos, format!("\t\"{key}\"\t\t\"{value}\""));
        } else {
            lines.push(format!("\t\"{key}\"\t\t\"{value}\""));
        }
    }
    lines.join(eol) + eol
}

fn read_cyberpunk_json(text: &str, key: &str) -> Option<String> {
    let root: serde_json::Value = serde_json::from_str(text).ok()?;
    for group in root.get("data")?.as_array()? {
        if let Some(opts) = group.get("options").and_then(|o| o.as_array()) {
            for opt in opts {
                if opt.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.eq_ignore_ascii_case(key)) {
                    let v = opt.get("value")?;
                    return Some(match v {
                        serde_json::Value::String(s) => s.clone(),
                        serde_json::Value::Bool(b) => b.to_string(),
                        serde_json::Value::Number(n) => n.to_string(),
                        _ => v.to_string(),
                    });
                }
            }
        }
    }
    None
}

fn patch_cyberpunk_json(text: &str, key: &str, value: &str) -> String {
    let Ok(mut root) = serde_json::from_str::<serde_json::Value>(text) else {
        return text.to_string();
    };
    if let Some(groups) = root.get_mut("data").and_then(|d| d.as_array_mut()) {
        'outer: for group in groups {
            if let Some(opts) = group.get_mut("options").and_then(|o| o.as_array_mut()) {
                for opt in opts {
                    if opt.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.eq_ignore_ascii_case(key)) {
                        if let Some(cur) = opt.get_mut("value") {
                            match cur {
                                serde_json::Value::Bool(_) => {
                                    *cur = serde_json::Value::Bool(value.eq_ignore_ascii_case("true") || value == "1");
                                }
                                serde_json::Value::Number(_) => {
                                    if let Ok(i) = value.parse::<i64>() {
                                        *cur = serde_json::Value::Number(i.into());
                                    } else if let Ok(f) = value.parse::<f64>() {
                                        if let Some(num) = serde_json::Number::from_f64(f) {
                                            *cur = serde_json::Value::Number(num);
                                        }
                                    }
                                }
                                _ => {
                                    *cur = serde_json::Value::String(value.to_string());
                                }
                            }
                        }
                        break 'outer;
                    }
                }
            }
        }
    }
    serde_json::to_string_pretty(&root).unwrap_or_else(|_| text.to_string())
}

fn read_lua_cfg(text: &str, key: &str) -> Option<String> {
    let bracketed = format!("[\"{key}\"]");
    for line in text.lines() {
        let t = line.trim();
        if let Some((lhs, rhs)) = t.split_once('=') {
            let l = lhs.trim();
            if l.eq_ignore_ascii_case(key) || l.eq_ignore_ascii_case(&bracketed) {
                return Some(rhs.trim().trim_end_matches(',').trim().to_string());
            }
        }
    }
    None
}

fn patch_lua_cfg(text: &str, key: &str, value: &str) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let bracketed = format!("[\"{key}\"]");
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| {
            let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
            let t = line.trim();
            if let Some((lhs, _)) = t.split_once('=') {
                let l = lhs.trim();
                if l.eq_ignore_ascii_case(key) || l.eq_ignore_ascii_case(&bracketed) {
                    found = true;
                    return format!("{indent}{l} = {value},");
                }
            }
            line.to_string()
        })
        .collect();
    if !found {
        let key_repr = if key.contains(' ') { bracketed } else { key.to_string() };
        if let Some(pos) = lines.iter().rposition(|l| l.trim() == "}") {
            lines.insert(pos, format!("\t{key_repr} = {value},"));
        }
    }
    lines.join(eol) + eol
}

fn read_hkcu_dword(path: &str, name: &str) -> Option<String> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(path)
        .ok()?
        .get_value::<u32, _>(name)
        .ok()
        .map(|v| v.to_string())
}

fn write_hkcu_dword(path: &str, name: &str, val: Option<u32>) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    match val {
        Some(v) => {
            let (k, _) = hkcu.create_subkey(path).map_err(|e| format!("Falha ao abrir {path}: {e}"))?;
            k.set_value(name, &v).map_err(|e| format!("Falha ao gravar {name}: {e}"))
        }
        None => {
            if let Ok(k) = hkcu.open_subkey_with_flags(path, KEY_SET_VALUE) {
                let _ = k.delete_value(name);
            }
            Ok(())
        }
    }
}

const DX_GPU_PREF_PATH: &str = "Software\\Microsoft\\DirectX\\UserGpuPreferences";
const APPCOMPAT_LAYERS_PATH: &str = "Software\\Microsoft\\Windows NT\\CurrentVersion\\AppCompatFlags\\Layers";

fn read_hkcu_str(path: &str, name: &str) -> Option<String> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(path)
        .ok()?
        .get_value::<String, _>(name)
        .ok()
}

fn write_hkcu_str(path: &str, name: &str, val: Option<&str>) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    match val.filter(|s| !s.trim().is_empty()) {
        Some(v) => {
            let (k, _) = hkcu.create_subkey(path).map_err(|e| format!("Falha ao abrir {path}: {e}"))?;
            k.set_value(name, &v).map_err(|e| format!("Falha ao gravar {name}: {e}"))
        }
        None => {
            if let Ok(k) = hkcu.open_subkey_with_flags(path, KEY_SET_VALUE) {
                let _ = k.delete_value(name);
            }
            Ok(())
        }
    }
}

fn read_dx_pref_token(raw: &str, key: &str) -> Option<String> {
    for part in raw.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            if k.trim().eq_ignore_ascii_case(key) {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn patch_dx_pref_token(raw: &str, key: &str, value: &str) -> String {
    let mut pairs: Vec<String> = Vec::new();
    let mut replaced = false;
    for part in raw.split(';') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if let Some((k, _)) = p.split_once('=') {
            if k.trim().eq_ignore_ascii_case(key) {
                if !replaced {
                    pairs.push(format!("{key}={value}"));
                    replaced = true;
                }
                continue;
            }
        }
        pairs.push(p.to_string());
    }
    if !replaced {
        pairs.push(format!("{key}={value}"));
    }
    format!("{};", pairs.join(";"))
}

fn read_appcompat_flag(raw: &str, flag: &str) -> String {
    let present = raw
        .split_whitespace()
        .any(|tok| tok.eq_ignore_ascii_case(flag));
    if present { "1".into() } else { "0".into() }
}

fn patch_appcompat_flag(raw: &str, flag: &str, enable: bool) -> String {
    let mut tokens: Vec<String> = raw
        .split_whitespace()
        .filter(|t| *t != "~")
        .filter(|t| !t.eq_ignore_ascii_case(flag))
        .map(String::from)
        .collect();
    if enable {
        tokens.push(flag.to_string());
    }
    if tokens.is_empty() {
        String::new()
    } else {
        format!("~ {}", tokens.join(" "))
    }
}

fn runtime_boosts_path() -> PathBuf {
    store::root().join("game_boosts.json")
}

fn load_all_runtime_boosts() -> BTreeMap<String, GameRuntimeBoost> {
    let p = runtime_boosts_path();
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn load_runtime_boost(game_id: &str) -> Option<GameRuntimeBoost> {
    load_all_runtime_boosts().remove(game_id)
}

fn save_runtime_boost(game_id: &str, boost: Option<GameRuntimeBoost>) -> Result<(), String> {
    let mut map = load_all_runtime_boosts();
    match boost {
        Some(b) => {
            map.insert(game_id.to_string(), b);
        }
        None => {
            map.remove(game_id);
        }
    }
    let json = serde_json::to_string_pretty(&map).map_err(|e| e.to_string())?;
    write_atomic(&runtime_boosts_path(), &json)
}

// ---------- Definição dos perfis por jogo ----------

struct GameSpec {
    primary_path: Option<PathBuf>,
    secondary_path: Option<PathBuf>,
    format: TargetFormat,
    summary: String,
    rules: Vec<Rule>,
}

fn docs_dir() -> PathBuf {
    std::env::var("USERPROFILE")
        .map(|u| PathBuf::from(u).join("Documents"))
        .unwrap_or_default()
}

fn local_dir() -> PathBuf {
    std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default()
}

fn roaming_dir() -> PathBuf {
    std::env::var("APPDATA").map(PathBuf::from).unwrap_or_default()
}

fn newest_file(paths: Vec<PathBuf>) -> Option<PathBuf> {
    paths
        .into_iter()
        .filter(|p| p.exists())
        .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
}

fn find_cs2_video() -> Option<PathBuf> {
    let mut cands = Vec::new();
    for base in [
        PathBuf::from(r"C:\Program Files (x86)\Steam\userdata"),
        PathBuf::from(r"C:\Program Files\Steam\userdata"),
    ] {
        if let Ok(rd) = fs::read_dir(&base) {
            for e in rd.flatten() {
                let p = e.path().join("730").join("local").join("cfg").join("cs2_video.txt");
                if p.exists() {
                    cands.push(p);
                }
            }
        }
    }
    newest_file(cands)
}

fn find_valorant_config(local: &Path) -> Option<PathBuf> {
    let cfg_root = local.join("VALORANT").join("Saved").join("Config");
    let mut cands = Vec::new();
    if let Ok(rd) = fs::read_dir(&cfg_root) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name == "crashreportclient" || name == "windows" {
                continue;
            }
            for sub in ["WindowsClient", "Windows"] {
                let p = e.path().join(sub).join("GameUserSettings.ini");
                if p.exists() {
                    cands.push(p);
                }
            }
        }
    }
    newest_file(cands)
}

fn find_cod_config(docs: &Path) -> Option<PathBuf> {
    let players = docs.join("Call of Duty").join("players");
    let mut cands = Vec::new();
    if let Ok(rd) = fs::read_dir(&players) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            if (name.starts_with("s.1.0.cod") && name.ends_with(".txt0"))
                || (name.starts_with("options.") && name.ends_with(".cst"))
            {
                cands.push(p);
            }
        }
    }
    newest_file(cands)
}

fn first_existing(paths: &[PathBuf]) -> Option<PathBuf> {
    paths.iter().find(|p| p.exists()).cloned()
}

fn rule(
    section: &'static str,
    key: &'static str,
    label: &'static str,
    target: impl Into<String>,
    kind: DisplayKind,
    reason: &'static str,
) -> Rule {
    let target_raw = target.into();
    let target_display = format_raw(Some(&target_raw), kind);
    Rule {
        section,
        key,
        label,
        target_raw,
        target_display,
        reason,
        display_kind: kind,
        secondary_file: false,
        implicit_default: None,
    }
}

fn secondary_rule(
    key: &'static str,
    label: &'static str,
    target: impl Into<String>,
    reason: &'static str,
) -> Rule {
    let target_raw = target.into();
    Rule {
        section: "",
        key,
        label,
        target_display: target_raw.clone(),
        target_raw,
        reason,
        display_kind: DisplayKind::Raw,
        secondary_file: true,
        implicit_default: None,
    }
}

fn build_spec(game: &Game, preset: Preset, hw: &HwProfile) -> Option<GameSpec> {
    let n = game.name.to_lowercase();
    let docs = docs_dir();
    let local = local_dir();
    let hz = hw.refresh_hz;

    // 1. Grand Theft Auto V / Enhanced
    if n.contains("grand theft auto v") || n.contains("gta v") {
        let enhanced = docs.join("Rockstar Games").join("GTAV Enhanced").join("settings.xml");
        let legacy = docs.join("Rockstar Games").join("GTA V").join("settings.xml");
        let p = first_existing(&[enhanced.clone(), legacy]).or(Some(enhanced));
        let fg_on = if hw.supports_frame_gen() {
            if hw.is_nvidia() { "1" } else { "2" }
        } else {
            "0"
        };
        let low_gpu = hw.is_integrated_or_low_end();
        let (upscaler, fg, fsr_q, shadow_q, grass_q, rt_q, mblur) = if low_gpu {
            match preset {
                Preset::Fps => (if hw.is_nvidia() { "2" } else { "3" }, "0", "1", "0", "0", "0", "0.000000"),
                Preset::Quality => (if hw.is_nvidia() { "2" } else { "3" }, "0", "2", "1", "1", "0", "0.000000"),
                Preset::Recommended => (if hw.is_nvidia() { "2" } else { "3" }, "0", "1", "1", "0", "0", "0.000000"),
            }
        } else {
            match preset {
                Preset::Fps => (if hw.is_nvidia() { "2" } else { "3" }, fg_on, "2", "2", "1", "1", "0.000000"),
                Preset::Quality => (if hw.is_nvidia() { "2" } else { "3" }, fg_on, "3", "3", "3", "3", "0.000000"),
                Preset::Recommended => (
                    if hw.is_nvidia() { "2" } else { "3" },
                    fg_on,
                    "3",
                    if hw.high_vram() { "3" } else { "2" },
                    "2",
                    if hw.high_vram() { "2" } else { "1" },
                    "0.000000",
                ),
            }
        };
        let mut rules = vec![
            rule("", "ResScalingType", "Upscaling", upscaler, DisplayKind::GtaUpscaler, "Ativa upscaling nativo ideal para sua GPU com ganho imediato de FPS"),
            rule("", "FrameGenType", "Gerador de Quadros", fg, DisplayKind::GtaFrameGen, if hw.supports_frame_gen() { "Dobra a fluidez em direção à taxa máxima do monitor" } else { "Desligado em GPU integrada/baixa VRAM para evitar câmera lenta" }),
            rule("", if hw.is_nvidia() { "dlssQuality" } else { "fsr3Quality" }, "Qualidade do Upscaling", fsr_q, DisplayKind::GtaFsrQual, "Equilíbrio entre nitidez e alto desempenho"),
            rule("", "ShadowQuality", "Qualidade das Sombras", shadow_q, DisplayKind::Tier03, "Reduz carga pesada de sombreamento em áreas urbanas"),
            rule("", "GrassQuality", "Qualidade da Grama", grass_q, DisplayKind::Tier03, "A grama no Ultra derruba o 1% Low em áreas rurais sem grande ganho visual"),
            rule("", "MotionBlurStrength", "Motion Blur", mblur, DisplayKind::FloatPct, "Remove borrão de movimento para imagem mais limpa"),
        ];
        if low_gpu {
            let (rw, rh) = if matches!(preset, Preset::Quality) { ("1600", "900") } else { ("1280", "720") };
            rules.insert(0, rule("", "ScreenWidth", "Largura da Resolução", rw, DisplayKind::Raw, "Reduz pixels renderizados em GPU integrada para ganho massivo de FPS"));
            rules.insert(1, rule("", "ScreenHeight", "Altura da Resolução", rh, DisplayKind::Raw, "Reduz pixels renderizados em GPU integrada (720p/900p)"));
        }
        if p.as_ref().is_some_and(|x| x.to_string_lossy().contains("Enhanced")) {
            rules.push(rule("", "RTShadows_Quality", "Sombras Ray Tracing", rt_q, DisplayKind::Tier03, "Equilibra o peso do Ray Tracing mantendo os reflexos e iluminação global"));
        }
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::XmlValueAttr,
            summary: "Ativa upscaling + Frame Gen ideais para sua GPU e ajusta grama/sombras para 1% Low estável.".into(),
            rules,
        });
    }

    // 2. Battlefield 6
    if n.contains("battlefield") && n.contains("6") {
        let p = first_existing(&[
            docs.join("Battlefield 6").join("settings").join("PROFSAVE_profile"),
            docs.join("Battlefield 6").join("settings").join("steam").join("PROFSAVE_profile"),
        ])
        .or_else(|| Some(docs.join("Battlefield 6").join("settings").join("PROFSAVE_profile")));
        let user_cfg = (!game.install_dir.is_empty()).then(|| PathBuf::from(&game.install_dir).join("user.cfg"));
        let threads = hw.frostbite_threads().to_string();
        let (shadow, vol, mesh, upsc_q) = match preset {
            Preset::Fps => ("0", "0", "1", "2"),
            Preset::Quality => ("2", "2", "2", "0"),
            Preset::Recommended => ("1", "0", "2", "1"),
        };
        let mut rules = vec![
            rule("", "GstRender.FullscreenRefreshRate", "Taxa de atualização", format!("{hz}.000000"), DisplayKind::Hz, "Sincroniza o jogo com a taxa máxima do monitor"),
            rule("", "GstRender.VSyncMode", "V-Sync", "0", DisplayKind::OnOff01, "Elimina input lag no multiplayer competitivo"),
            rule("", "GstRender.AMDNvidiaUpscalingQuality", "Qualidade do Upscaling", upsc_q, DisplayKind::BfUpscaleQual, "Mantém nitidez com folga de GPU em mapas 64/128 jogadores"),
            rule("", "GstRender.ShadowQuality", "Sombras", shadow, DisplayKind::Tier03, "Alivia o custo de CPU e GPU em combates intensos"),
            rule("", "GstRender.VolumetricQuality", "Qualidade Volumétrica", vol, DisplayKind::Tier03, "Fumaça e névoa volumétrica custam até 15% de FPS"),
            rule("", "GstRender.MeshQuality", "Qualidade de Malha", mesh, DisplayKind::Tier03, "Mantém visibilidade de inimigos à distância"),
            rule("", "GstRender.FilmGrain", "Granulação de Filme", "0", DisplayKind::OnOff01, "Melhora clareza visual"),
            rule("", "GstRender.ChromaticAberration", "Aberração Cromática", "0", DisplayKind::OnOff01, "Remove distorção nas bordas da tela"),
            rule("", "GstRender.LensDistortion", "Distorção de Lente", "0", DisplayKind::OnOff01, "Imagem mais limpa para mira"),
        ];
        if hw.is_nvidia() {
            rules.insert(2, rule("", "GstRender.NvidiaLowLatency", "NVIDIA Reflex", "2", DisplayKind::OnOff01, "Reduz latência entre comando e quadro exibido"));
        } else if hw.is_amd() {
            rules.insert(2, rule("", "GstRender.AMDLowLatency", "AMD Anti-Lag", "1", DisplayKind::OnOff01, "Reduz latência entre comando e quadro exibido"));
        }
        if user_cfg.is_some() {
            rules.push(secondary_rule("Thread.ProcessorCount", "Threads CPU (user.cfg)", threads.clone(), "Evita gargalo de CPU em Frostbite deixando folga para o sistema"));
            rules.push(secondary_rule("Thread.MaxProcessorCount", "Máx. Threads CPU (user.cfg)", threads, "Limita threads de render ao ponto ótimo do seu processador"));
            rules.push(secondary_rule("Thread.MinFreeProcessorCount", "Reserva de CPU (user.cfg)", "0", "Impede engasgos ao alternar cargas no Frostbite"));
        }
        return Some(GameSpec {
            primary_path: p,
            secondary_path: user_cfg,
            format: TargetFormat::SpaceKv,
            summary: format!("Ajusta latência baixa, visibilidade competitiva, {hz} Hz e threads da CPU em user.cfg."),
            rules,
        });
    }

    // 3. Battlefield 4
    if n.contains("battlefield 4") || n.contains("battlefield™ 4") {
        let p = Some(docs.join("Battlefield 4").join("settings").join("PROFSAVE_profile"));
        let (shadow, post, effects) = match preset {
            Preset::Fps => ("1", "1", "1"),
            Preset::Quality => ("3", "3", "3"),
            Preset::Recommended => ("2", "2", "2"),
        };
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::SpaceKv,
            summary: format!("Destrava a taxa de atualização para {hz} Hz e limpa Motion Blur/V-Sync para latência mínima."),
            rules: vec![
                rule("", "GstRender.FullscreenRefreshRate", "Taxa de atualização", format!("{hz}.000000"), DisplayKind::Hz, "Estava limitado a 60 Hz — libera a fluidez total do monitor"),
                rule("", "GstRender.VSyncEnabled", "V-Sync", "0", DisplayKind::OnOff01, "Remove atraso de resposta"),
                rule("", "GstRender.MotionBlurEnabled", "Motion Blur", "0", DisplayKind::OnOff01, "Clareza máxima em giros rápidos"),
                rule("", "GstRender.MotionBlur", "Intensidade Motion Blur", "0.000000", DisplayKind::FloatPct, "Zera o borrão de movimento"),
                rule("", "GstRender.ShadowQuality", "Sombras", shadow, DisplayKind::Tier03, "Estabiliza o 1% Low em explosões"),
                rule("", "GstRender.PostProcessQuality", "Pós-processamento", post, DisplayKind::Tier03, "Reduz sobrecarga sem perder nitidez"),
                rule("", "GstRender.EffectsQuality", "Efeitos", effects, DisplayKind::Tier03, "Mantém FPS alto em fumaça e destruição"),
            ],
        });
    }

    // 4. Assassin's Creed Origins
    if n.contains("assassin") && n.contains("origins") {
        let p = Some(docs.join("Assassin's Creed Origins").join("ACO.ini"));
        let (cloud, fog, shadow, clutter, aa) = match preset {
            Preset::Fps => ("0", "1", "2", "2", "1"),
            Preset::Quality => ("2", "2", "5", "4", "2"),
            Preset::Recommended => ("1", "1", "3", "3", "1"),
        };
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::IniSection,
            summary: "Alivia nuvens volumétricas, névoa e sombras (maiores drenos de FPS da engine AnvilNext 2.0).".into(),
            rules: vec![
                rule("Graphics", "RefreshRate", "Taxa de atualização", hz.to_string(), DisplayKind::Hz, "Usa a taxa nativa máxima do monitor"),
                rule("Graphics", "VSyncMode", "V-Sync", "0", DisplayKind::OnOff01, "Evita travas artificiais de quadros"),
                rule("Graphics", "Cloud", "Nuvens Volumétricas", cloud, DisplayKind::Tier03, "Nuvens no Ultra drenam até 15% de GPU"),
                rule("Graphics", "Fog", "Névoa Volumétrica", fog, DisplayKind::Tier03, "Ganho consistente de FPS em Alexandria e desertos"),
                rule("Graphics", "Shadow", "Sombras", shadow, DisplayKind::Tier05, "Alto oferece quase o mesmo visual do Ultra com muito mais 1% Low"),
                rule("Graphics", "Clutter", "Detalhes do Terreno", clutter, DisplayKind::Tier05, "Reduz peso de CPU em cidades cheias"),
                rule("Graphics", "Antialiasing", "Anti-Aliasing", aa, DisplayKind::Tier03, "Equilibra nitidez sem pesar a placa"),
            ],
        });
    }

    // 5. Assassin's Creed Mirage
    if n.contains("assassin") && n.contains("mirage") {
        let p = Some(docs.join("Assassin's Creed Mirage").join("ACMirage.ini"));
        let upsc = if hw.is_nvidia() { "1" } else if hw.is_amd() { "2" } else { "3" };
        let (cloud, shadow, ssao, mblur) = match preset {
            Preset::Fps => ("1", "2", "1", "0"),
            Preset::Quality => ("3", "4", "3", "0"),
            Preset::Recommended => ("2", "3", "2", "0"),
        };
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::IniSection,
            summary: "Ativa upscaling nativo para sua GPU e ajusta nuvens, sombras e SSAO em Bagdá.".into(),
            rules: vec![
                rule("Graphics", "RefreshRate", "Taxa de atualização", hz.to_string(), DisplayKind::Hz, "Sincroniza com a taxa máxima do monitor"),
                rule("Graphics", "VSyncMode", "V-Sync", "0", DisplayKind::OnOff01, "Destrava o FPS com menor latência"),
                rule("Graphics", "UpsampleType", "Upscaling", upsc, DisplayKind::AcMirageUpscale, "Ativa FSR/DLSS/XeSS ideal para sua GPU"),
                rule("Graphics", "Cloud", "Nuvens Volumétricas", cloud, DisplayKind::Tier04, "Reduz custo pesado de céu volumétrico"),
                rule("Graphics", "Shadow", "Sombras", shadow, DisplayKind::Tier05, "Melhora estabilidade em ruas densas"),
                rule("Graphics", "SSAO", "Oclusão de Ambiente", ssao, DisplayKind::Tier04, "Ótimo equilíbrio entre profundidade e FPS"),
                rule("Graphics", "MotionBlur", "Motion Blur", mblur, DisplayKind::OnOff01, "Deixa o parkour e combate mais nítidos"),
            ],
        });
    }

    // 6. Assassin's Creed Black Flag / Resynced
    if n.contains("black flag") {
        let p = first_existing(&[
            docs.join("Assassin's Creed IV Black Flag").join("Assassin4.ini"),
            docs.join("Assassin's Creed Black Flag Resynced").join("Assassin4.ini"),
        ])
        .or_else(|| Some(docs.join("Assassin's Creed IV Black Flag").join("Assassin4.ini")));
        let (godrays, volfog, shadow) = match preset {
            Preset::Fps => ("0", "0", "1"),
            Preset::Quality => ("2", "1", "2"),
            Preset::Recommended => ("1", "1", "2"),
        };
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::IniSection,
            summary: format!("Destrava o RefreshRate (estava em 60 Hz → {hz} Hz), desativa PhysX Apex e remove Motion Blur."),
            rules: vec![
                rule("Graphics_DX11", "RefreshRate", "Taxa de atualização", hz.to_string(), DisplayKind::Hz, "Substitui o limite padrão de 60 Hz pela taxa real do monitor"),
                rule("Graphics_DX11", "DisplayableRefreshRate", "Taxa exibida", hz.to_string(), DisplayKind::Hz, "Garante que a engine reconheça o Hz máximo"),
                rule("Graphics_DX11", "VSync", "V-Sync", "0", DisplayKind::OnOff01, "Evita trava dupla em 30/60 FPS no Black Flag"),
                rule("Graphics_DX11", "ApexParticles", "Partículas PhysX (Apex)", "0", DisplayKind::OnOff01, "PhysX em CPU causa quedas bruscas em batalhas navais"),
                rule("Graphics_DX11", "MotionBlur", "Motion Blur", "0", DisplayKind::OnOff01, "Imagem mais nítida em movimento"),
                rule("Graphics_DX11", "GodRays", "God Rays", godrays, DisplayKind::Tier03, "Alivia o custo em cenas de pôr do sol"),
                rule("Graphics_DX11", "UseVolumetricFog", "Névoa Volumétrica", volfog, DisplayKind::OnOff01, "Equilibra atmosfera e FPS"),
                rule("Graphics_DX11", "ShadowQuality", "Sombras", shadow, DisplayKind::Tier03, "Mantém alta fidelidade sem sobrecarregar DX11"),
            ],
        });
    }

    // 7. Diablo IV
    if n.contains("diablo") && n.contains("iv") {
        let p = Some(docs.join("Diablo IV").join("LocalPrefs.txt"));
        let (shadow, fog, clutter, rt_shad, rt_refl, fsr_val) = match preset {
            Preset::Fps => ("1", "1", "2", "0", "0", "3"),
            Preset::Quality => ("3", "2", "4", "1", "2", "2"),
            Preset::Recommended => ("2", "1", "3", "0", "0", "2"),
        };
        let mut rules = vec![
            rule("", "LimitForegroundFPS", "Limitar FPS em 1º plano", "0", DisplayKind::OnOff01, "Destrava o FPS para aproveitar toda a taxa do monitor"),
            rule("", "ShadowQuality", "Sombras", shadow, DisplayKind::Tier04, "Reduz quedas de 1% Low quando há dezenas de monstros na tela"),
            rule("", "FogQuality", "Névoa", fog, DisplayKind::Tier03, "Ganha FPS em masmorras e marés infernais"),
            rule("", "ClutterQuality", "Detalhes do Cenário", clutter, DisplayKind::Tier04, "Alivia CPU/GPU em cidades movimentadas"),
            rule("", "RaytracedShadowsQuality", "Sombras Ray Tracing", rt_shad, DisplayKind::Tier04, "RT no Diablo IV consome muita VRAM e reduz o 1% Low"),
            rule("", "RaytracedReflectionsQuality", "Reflexos Ray Tracing", rt_refl, DisplayKind::Tier04, "Desativar reflexos RT evita micro-stutters em combate"),
        ];
        if hw.is_nvidia() {
            rules.push(rule("", "DLSS", "NVIDIA DLSS", fsr_val, DisplayKind::D4Fsr, "Upscaling nativo NVIDIA para alta fluidez"));
            rules.push(rule("", "Reflex", "NVIDIA Reflex", "2", DisplayKind::OnOff01, "Menor latência de cliques e skills"));
        } else {
            rules.push(rule("", "FSR3", "AMD FSR 3", fsr_val, DisplayKind::D4Fsr, "Upscaling AMD ideal mantendo alta nitidez"));
        }
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::QuotedSpaceKv,
            summary: "Remove travas de FPS e peso excessivo de RT/sombras para 1% Low liso em combates densos.".into(),
            rules,
        });
    }

    // 8. The Witcher 3: Wild Hunt
    if n.contains("witcher 3") {
        let dx12 = docs.join("The Witcher 3").join("dx12user.settings");
        let dx11 = docs.join("The Witcher 3").join("user.settings");
        let p = first_existing(&[dx12.clone(), dx11]).or(Some(dx12));
        let low_gpu = hw.is_integrated_or_low_end();
        let fg = if hw.supports_frame_gen() { "1" } else { "0" };
        // Valores oficiais do graphics.xml do The Witcher 3 Next-Gen:
        // AAMode: 5=FSR2, 6=DLSS, 7=XeSS | FSR2Quality: 2=Qualidade, 3=Equilibrado, 4=Desempenho, 5=Desempenho Ultra
        // DLSSQuality: 1=Qualidade, 2=Equilibrado, 3=Desempenho, 4=Desempenho Ultra
        let (fsr_q, dlss_q, hair, grass, shadow_q, ssao) = if low_gpu {
            match preset {
                Preset::Fps => ("5", "4", "0", "800", "0", "0"),
                Preset::Quality => ("3", "2", "0", "1600", "1", "1"),
                Preset::Recommended => ("4", "3", "0", "1200", "0", "0"),
            }
        } else if hw.high_vram() {
            match preset {
                Preset::Fps => ("3", "2", "0", "3000", "0", "1"),
                Preset::Quality => ("2", "1", "1", "6000", "2", "3"),
                Preset::Recommended => ("2", "1", "0", "4500", "1", "2"),
            }
        } else {
            match preset {
                Preset::Fps => ("4", "3", "0", "2000", "0", "1"),
                Preset::Quality => ("2", "1", "0", "4200", "2", "2"),
                Preset::Recommended => ("3", "2", "0", "3000", "1", "1"),
            }
        };
        let mut rules = Vec::new();
        if low_gpu {
            let res = if matches!(preset, Preset::Quality) { "\"1600x900\"" } else { "\"1280x720\"" };
            rules.push(rule(
                "Viewport",
                "Resolution",
                "Resolução",
                res,
                DisplayKind::QuotedRaw,
                "Em GPU integrada, baixar de 1080p para 720p/900p corta mais da metade dos pixels e pode dobrar o FPS",
            ));
        }
        rules.extend([
            rule("Viewport", "VSync", "V-Sync", "false", DisplayKind::OnOffBool, "Elimina latência extra"),
            rule("Engine", "LimitFPS", "Limite de FPS", "0", DisplayKind::Raw, "Destrava o limite real de quadros em [Engine]"),
            rule("Rendering", "HairWorksLevel", "NVIDIA HairWorks", hair, DisplayKind::W3HairWorks, "HairWorks causa quedas bruscas em lobos e monstros sem ganho proporcional"),
            rule("Rendering", "GrassDensity", "Densidade da Grama", grass, DisplayKind::Raw, "Ajustada para a capacidade real da sua GPU, mantendo 1% Low estável"),
            rule("Rendering", "CascadeShadowQuality", "Sombras em Cascata", shadow_q, DisplayKind::Tier03, "Reduz carga pesada de sombreamento em cidades e florestas"),
        ]);
        if low_gpu {
            rules.push(rule("PostProcess", "SSAOEnabled", "Oclusão de Ambiente (SSAO)", ssao, DisplayKind::Tier03, "Remove HBAO+ pesado para ganhar FPS real em GPU integrada"));
        }
        let fg_reason = if hw.supports_frame_gen() {
            "Geração de quadros fluida para GPUs dedicadas com folga de VRAM"
        } else {
            "Mantido desligado em GPU integrada/baixa VRAM (Frame Gen abaixo de 40 FPS causa câmera lenta)"
        };
        if hw.is_nvidia() {
            rules.push(rule("Viewport", "ReflexMode", "NVIDIA Reflex", "2", DisplayKind::OnOff01, "Reduz latência em DX12"));
            rules.push(rule("PostProcess", "AAMode", "Modo de Upscaling", "6", DisplayKind::W3AaMode, "Ativa efetivamente o NVIDIA DLSS no lugar do TAAU/XeSS"));
            rules.push(rule("PostProcess", "DLSSQuality", "Qualidade DLSS", dlss_q, DisplayKind::W3Dlss, "Upscaling nativo NVIDIA"));
            rules.push(rule("PostProcess", "DLSSGMode", "DLSS Frame Gen", fg, DisplayKind::OnOff01, fg_reason));
        } else if hw.is_intel() {
            rules.push(rule("Viewport", "AMDAntiLag", "AMD Anti-Lag", "0", DisplayKind::OnOff01, "Recurso exclusivo AMD — mantido desligado em GPU Intel"));
            rules.push(rule("PostProcess", "AAMode", "Modo de Upscaling", "5", DisplayKind::W3AaMode, "Ativa efetivamente o AMD FSR 2 (mais leve que XeSS em Intel UHD)"));
            rules.push(rule("PostProcess", "FSR2Quality", "Qualidade FSR 2", fsr_q, DisplayKind::W3Fsr2, "Reduz resolução interna para ganhar FPS real em GPU Intel"));
            rules.push(rule("PostProcess", "FSRFramegen", "FSR Frame Gen", fg, DisplayKind::OnOff01, fg_reason));
            if low_gpu {
                rules.push(rule("PostProcess", "XessFrameGeneration", "XeSS Frame Gen", "false", DisplayKind::OnOffBool, fg_reason));
            }
        } else {
            rules.push(rule("Viewport", "AMDAntiLag", "AMD Anti-Lag", "1", DisplayKind::OnOff01, "Reduz latência em DX12"));
            rules.push(rule("PostProcess", "AAMode", "Modo de Upscaling", "5", DisplayKind::W3AaMode, "Ativa efetivamente o AMD FSR 2"));
            rules.push(rule("PostProcess", "FSR2Quality", "Qualidade FSR 2", fsr_q, DisplayKind::W3Fsr2, "Aumenta FPS mantendo nitidez das texturas"));
            rules.push(rule("PostProcess", "FSRFramegen", "FSR Frame Gen", fg, DisplayKind::OnOff01, fg_reason));
        }
        let summary = if low_gpu {
            "Perfil leve para GPU integrada/baixa VRAM: ajusta resolução para 720p/900p, ativa FSR 2 real (AAMode=5), desliga SSAO/HairWorks e mantém Frame Gen desligado.".into()
        } else {
            "Ativa upscaling real (DLSS/FSR 2), destrava LimitFPS em [Engine] e elimina o peso do HairWorks em DX12.".into()
        };
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::IniSection,
            summary,
            rules,
        });
    }

    // 9. Ghost Recon Wildlands
    if n.contains("wildlands") {
        let p = Some(docs.join("My Games").join("Ghost Recon Wildlands").join("GRW.ini"));
        let (shadow, grass, godrays, ao) = match preset {
            Preset::Fps => ("1", "2", "1", "1"),
            Preset::Quality => ("3", "3", "2", "2"),
            Preset::Recommended => ("2", "3", "1", "2"),
        };
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::IniSection,
            summary: "Remove Turf/LongRangeShadows e Motion Blur — os maiores responsáveis por quedas no Wildlands.".into(),
            rules: vec![
                rule("Display Settings", "RefreshRate", "Taxa de atualização", hz.to_string(), DisplayKind::Hz, "Sincroniza com a taxa máxima do monitor"),
                rule("Display Settings", "VSync", "V-Sync", "0", DisplayKind::OnOff01, "Remove trava e input lag"),
                rule("Quality And Performance", "EnhancedGrass", "Turf Effects (Grama NVIDIA)", "0", DisplayKind::OnOff01, "Turf Effects derruba até 25% do FPS mesmo em GPUs topo de linha"),
                rule("Quality And Performance", "LongRangeShadows", "Sombras de Longa Distância", "0", DisplayKind::OnOff01, "Alto impacto em GPU e quase imperceptível em gameplay"),
                rule("Quality And Performance", "ShadowQuality", "Sombras", shadow, DisplayKind::Tier03, "Mantém sombras definidas com ganho de 1% Low"),
                rule("Quality And Performance", "GrassQuality", "Qualidade da Vegetação", grass, DisplayKind::Tier03, "Equilíbrio para biomas de selva"),
                rule("Quality And Performance", "GodRays", "God Rays", godrays, DisplayKind::Tier03, "Reduz custo em florestas densas"),
                rule("Quality And Performance", "AmbientOcclusion", "Oclusão de Ambiente", ao, DisplayKind::Tier03, "Visual rico sem o peso extremo de HBAO+"),
                rule("Quality And Performance", "MotionBlur", "Motion Blur", "0", DisplayKind::OnOff01, "Mira mais limpa"),
            ],
        });
    }

    // 10. Ghost Recon Breakpoint
    if n.contains("breakpoint") {
        let p = Some(docs.join("My Games").join("Ghost Recon Breakpoint").join("GRB.ini"));
        let (fog, shadow, ssr, ao) = match preset {
            Preset::Fps => ("1", "2", "1", "2"),
            Preset::Quality => ("3", "4", "3", "4"),
            Preset::Recommended => ("2", "3", "2", "3"),
        };
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::IniSection,
            summary: "Desativa V-Sync/Motion Blur e reduz névoa volumétrica e sombras do Ultra para Alto.".into(),
            rules: vec![
                rule("Display Settings", "RefreshRateNumerator", "Taxa de atualização", hz.to_string(), DisplayKind::Hz, "Usa a taxa nativa máxima do monitor"),
                rule("Display Settings", "VSync", "V-Sync", "0", DisplayKind::OnOff01, "Estava ligado — reduz latência e destrava quadros"),
                rule("Quality And Performance", "VolumetricFog", "Névoa Volumétrica", fog, DisplayKind::Tier04, "Névoa no Ultra custa até 20% de FPS no Breakpoint"),
                rule("Quality And Performance", "ShadowQuality", "Sombras", shadow, DisplayKind::Tier04, "Alto oferece ganho sólido sem perder qualidade"),
                rule("Quality And Performance", "ScreenSpaceReflections", "Reflexos SSR", ssr, DisplayKind::Tier03, "Reduz peso em chuva e lagos"),
                rule("Quality And Performance", "AmbientOcclusion", "Oclusão de Ambiente", ao, DisplayKind::Tier04, "Mantém profundidade de cena com melhor 1% Low"),
                rule("Quality And Performance", "LongRangeShadows", "Sombras de Longa Distância", "0", DisplayKind::OnOff01, "Ganha FPS em áreas abertas"),
                rule("Quality And Performance", "MotionBlur", "Motion Blur", "0", DisplayKind::OnOff01, "Melhora clareza em combate"),
            ],
        });
    }

    // 11. The Division 2
    if n.contains("division 2") {
        let p = Some(docs.join("My Games").join("Tom Clancy's The Division 2").join("graphic settings.cfg"));
        let (fog, shadow, ssr, ao) = match preset {
            Preset::Fps => ("2", "2", "2", "2"),
            Preset::Quality => ("4", "5", "4", "4"),
            Preset::Recommended => ("3", "3", "3", "3"),
        };
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::LuaTableCfg,
            summary: "Alivia névoa volumétrica e sombras na engine Snowdrop (+15–25% de FPS) e limpa pós-efeitos.".into(),
            rules: vec![
                rule("", "fog", "Névoa Volumétrica", fog, DisplayKind::Tier05, "Maior vilão de FPS no Division 2 (Ultra → Alto ganha até 18%)"),
                rule("", "shadow quality2", "Sombras", shadow, DisplayKind::Tier05, "Melhora 1% Low em tiroteios com explosões"),
                rule("", "ss reflection3", "Reflexos SSR", ssr, DisplayKind::Tier04, "Reduz peso em ruas molhadas"),
                rule("", "ssao quality 2", "Oclusão de Ambiente", ao, DisplayKind::Tier04, "Equilíbrio entre visual e desempenho"),
                rule("", "chromatic aberration", "Aberração Cromática", "false", DisplayKind::OnOffBool, "Remove distorção de cor nas bordas"),
                rule("", "vignette", "Vinheta", "false", DisplayKind::OnOffBool, "Clareia cantos da tela para melhor visibilidade"),
            ],
        });
    }

    // 12. The Division 1
    if n.contains("the division") {
        let p = Some(docs.join("My Games").join("Tom Clancy's The Division").join("graphic settings.cfg"));
        let (fog, ssr, ao) = match preset {
            Preset::Fps => ("2", "2", "2"),
            Preset::Quality => ("4", "4", "4"),
            Preset::Recommended => ("3", "3", "3"),
        };
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::LuaTableCfg,
            summary: "Ajusta névoa volumétrica e reflexos na engine Snowdrop e limpa aberração cromática.".into(),
            rules: vec![
                rule("", "volumetric fog4", "Névoa Volumétrica", fog, DisplayKind::Tier05, "Reduz peso em nevascas sem perder atmosfera"),
                rule("", "ss reflection3", "Reflexos SSR", ssr, DisplayKind::Tier04, "Ganha FPS em ruas com neve/gelo"),
                rule("", "ssao quality 2", "Oclusão de Ambiente", ao, DisplayKind::Tier04, "Mantém profundidade com mais fluidez"),
                rule("", "chromatic aberration", "Aberração Cromática", "false", DisplayKind::OnOffBool, "Imagem mais nítida"),
                rule("", "vignette", "Vinheta", "false", DisplayKind::OnOffBool, "Mais visibilidade periférica"),
            ],
        });
    }

    // 13. Crimson Desert
    if n.contains("crimson desert") {
        let p = Some(local.join("Pearl Abyss").join("CD").join("save").join("user_engine_option_save.xml"));
        let fg_str = if hw.supports_frame_gen() { "True" } else { "False" };
        let (scale, gfx_tpl) = if hw.is_integrated_or_low_end() {
            match preset {
                Preset::Fps => ("Performance", "/OS_M_Windows::Medium.engineoptiongraphics"),
                Preset::Quality => ("Balanced", "/OS_M_Windows::High.engineoptiongraphics"),
                Preset::Recommended => ("Performance", "/OS_M_Windows::Medium.engineoptiongraphics"),
            }
        } else {
            match preset {
                Preset::Fps => ("Balanced", "/OS_M_Windows::High.engineoptiongraphics"),
                Preset::Quality => ("AA", "/OS_M_Windows::Cinematic.engineoptiongraphics"),
                Preset::Recommended => (
                    if hw.high_vram() { "Quality" } else { "Balanced" },
                    if hw.high_vram() {
                        "/OS_M_Windows::VeryHigh.engineoptiongraphics"
                    } else {
                        "/OS_M_Windows::High.engineoptiongraphics"
                    },
                ),
            }
        };
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::XmlCrimsonDesert,
            summary: "Ativa Anti-Lag/Reflex + Frame Gen (quando suportado), desliga V-Sync e ajusta escala de upscaling/preset gráfico.".into(),
            rules: vec![
                rule("_value", "_enableVsync", "V-Sync", "Off", DisplayKind::OnOffText, "Evita trava artificial e reduz input lag"),
                rule("_value", "_enableNvidiaReflex", "Baixa Latência (Anti-Lag / Reflex)", "True", DisplayKind::OnOffBool, "Diminui atraso de resposta"),
                rule("_value", "_enableFrameGeneration", "Gerador de Quadros", fg_str, DisplayKind::OnOffBool, if hw.supports_frame_gen() { "Mantém fluidez elevada no mundo aberto" } else { "Desligado em GPU integrada/baixa VRAM para evitar câmera lenta" }),
                rule("_select", "_upscaleResolution", "Escala de Upscaling", scale, DisplayKind::CdUpscaleScale, "Trocar AA nativo por Upscaling aumenta bastante o FPS mantendo nitidez"),
                rule("Template", "_graphicsOption", "Preset Gráfico Base", gfx_tpl, DisplayKind::CdPreset, "Equilibra fidelidade visual com 1% Low consistente"),
            ],
        });
    }

    // 14. Rise of the Tomb Raider (Registro HKCU)
    if n.contains("rise of the tomb raider") {
        let reg_path = "Software\\Crystal Dynamics\\Rise of the Tomb Raider\\Graphics".to_string();
        let (shadow, soft_shadow, foliage, tressfx) = match preset {
            Preset::Fps => ("1", "1", "1", "0"),
            Preset::Quality => ("3", "2", "2", "1"),
            Preset::Recommended => ("2", "2", "2", "1"),
        };
        return Some(GameSpec {
            primary_path: None,
            secondary_path: None,
            format: TargetFormat::RegistryHkcu(reg_path),
            summary: "Mantém DirectX 12 + Async Compute ativos, desliga Motion Blur/Film Grain e calibra sombras.".into(),
            rules: vec![
                rule("", "RefreshRate", "Taxa de atualização", hz.to_string(), DisplayKind::Hz, "Usa a taxa máxima nativa do monitor"),
                rule("", "VSync", "V-Sync", "0", DisplayKind::OnOff01, "Evita latência e quedas para metade do Hz"),
                rule("", "EnableDX12", "DirectX 12", "1", DisplayKind::OnOff01, "Reduz gargalo de CPU em áreas abertas (Vale Geotérmico)"),
                rule("", "AsyncCompute", "Async Compute", "1", DisplayKind::OnOff01, "Aproveita filas assíncronas da GPU em DX12"),
                rule("", "ShadowQuality", "Qualidade das Sombras", shadow, DisplayKind::Tier03, "Muito Alto entrega quase o mesmo visual do Ultra com mais FPS"),
                rule("", "SoftShadowQuality", "Sombras Suaves", soft_shadow, DisplayKind::Tier03, "Equilíbrio ideal sem pesar a GPU"),
                rule("", "DynamicFoliage", "Folhagem Dinâmica", foliage, DisplayKind::Tier03, "Evita quedas em florestas densas"),
                rule("", "TressFX", "Cabelo PureHair", tressfx, DisplayKind::OnOff01, "Ajustado ao perfil escolhido"),
                rule("", "MotionBlur", "Motion Blur", "0", DisplayKind::OnOff01, "Imagem mais limpa em movimento"),
                rule("", "FilmGrain", "Granulação de Filme", "0", DisplayKind::OnOff01, "Remove ruído artificial"),
            ],
        });
    }

    // 15. Counter-Strike 2 (cs2_video.txt — Valve KeyValues)
    if n.contains("counter-strike 2") || n == "cs2" || n.contains("counter-strike") {
        let p = find_cs2_video();
        let low_gpu = hw.is_integrated_or_low_end();
        let (msaa, shadow, shader, particle, ao, hdr) = if low_gpu {
            ("0", "0", "0", "0", "0", "0")
        } else {
            match preset {
                Preset::Fps => ("2", "1", "0", "0", "0", "0"),
                Preset::Quality => ("4", "2", "1", "1", "2", "1"),
                Preset::Recommended => ("2", "2", "0", "0", "1", "1"),
            }
        };
        let reflex = if hw.is_nvidia() { "1" } else { "0" };
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::ValveKv,
            summary: if low_gpu {
                "Preset competitivo leve para GPU integrada/baixa VRAM: desativa MSAA/AO/HDR e reduz sombras/partículas para maximizar 1% Low no CS2.".into()
            } else {
                "Preset competitivo CS2: V-Sync desligado, Reflex ativo (NVIDIA), sombras calibradas para visibilidade tática e 1% Low estável.".into()
            },
            rules: vec![
                rule("", "setting.mat_vsync", "V-Sync", "0", DisplayKind::OnOff01, "Elimina input lag em partidas competitivas"),
                rule("", "setting.r_low_latency", "NVIDIA Reflex / Baixa Latência", reflex, DisplayKind::OnOff01, if hw.is_nvidia() { "Reduz latência de clique para tela" } else { "Desligado fora de GPUs NVIDIA" }),
                rule("", "setting.msaa_samples", "Antisserrilhamento MSAA", msaa, DisplayKind::Raw, "MSAA 2x/0x dá salto enorme de FPS sem perder nitidez de mira"),
                rule("", "setting.csm_max_shadow_dist_override", "Qualidade de Sombras", shadow, DisplayKind::Tier03, "Mantém sombras competitivas sem derrubar o 1% Low"),
                rule("", "setting.shaderquality", "Detalhe de Shaders", shader, DisplayKind::Tier03, "Reduz peso de fumaças e molotovs"),
                rule("", "setting.r_particle_global_detail", "Detalhe de Partículas", particle, DisplayKind::Tier03, "Evita quedas de FPS dentro de smokes e explosões"),
                rule("", "setting.r_aoproxy_enable", "Oclusão de Ambiente", ao, DisplayKind::Tier03, "Alto custo em GPU com pouco impacto competitivo"),
                rule("", "setting.r_csgo_hdr_mode", "HDR / Qualidade", hdr, DisplayKind::OnOff01, "Modo Desempenho reduz custo de pós-processamento"),
            ],
        });
    }

    // 16. Valorant (GameUserSettings.ini)
    if n.contains("valorant") {
        let p = find_valorant_config(&local);
        let low_gpu = hw.is_integrated_or_low_end();
        let (mat, tex, det, ui, bloom) = if low_gpu {
            ("0", "0", "0", "0", "False")
        } else {
            match preset {
                Preset::Fps => ("0", "0", "0", "0", "False"),
                Preset::Quality => ("2", "2", "2", "1", "True"),
                Preset::Recommended => ("0", "1", "0", "0", "False"),
            }
        };
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::IniSection,
            summary: "Preset competitivo Valorant: V-Sync desligado, Bloom/Vinheta removidos e qualidade de material/detalhes otimizada para latência mínima.".into(),
            rules: vec![
                rule("/Script/ShooterGame.ShooterGameUserSettings", "bUseVSync", "V-Sync", "False", DisplayKind::OnOffBool, "Elimina atraso de resposta").with_default("False"),
                rule("ScalabilityGroups", "sg.ShadowQuality", "Sombras", "0", DisplayKind::Tier03, "Gera mais clareza visual e maior 1% Low"),
                rule("ScalabilityGroups", "sg.EffectsQuality", "Qualidade de Materiais/Efeitos", mat, DisplayKind::Tier03, "Evita quedas em habilidades simultâneas"),
                rule("ScalabilityGroups", "sg.TextureQuality", "Qualidade de Texturas", tex, DisplayKind::Tier03, "Ajustado à VRAM disponível"),
                rule("ScalabilityGroups", "sg.ViewDistanceQuality", "Qualidade de Detalhes", det, DisplayKind::Tier03, "Reduz geometria secundária desnecessária"),
                rule("ScalabilityGroups", "sg.PostProcessQuality", "Pós-processamento / UI", ui, DisplayKind::Tier03, "Imagem mais limpa em trocas rápidas"),
                rule("/Script/ShooterGame.ShooterGameUserSettings", "bUseBloom", "Bloom", bloom, DisplayKind::OnOffBool, "Remove brilho excessivo em habilidades"),
            ],
        });
    }

    // 17. Fortnite (GameUserSettings.ini)
    if n.contains("fortnite") {
        let p = Some(local.join("FortniteGame").join("Saved").join("Config").join("WindowsClient").join("GameUserSettings.ini"));
        let low_gpu = hw.is_integrated_or_low_end();
        let (shadow, effects, view, pp, grass) = if low_gpu {
            ("0", "0", "0", "0", "False")
        } else {
            match preset {
                Preset::Fps => ("0", "0", "1", "0", "False"),
                Preset::Quality => ("2", "2", "3", "2", "True"),
                Preset::Recommended => ("0", "1", "2", "0", "False"),
            }
        };
        let mut rules = vec![
            rule("/Script/FortniteGame.FortGameUserSettings", "bUseVSync", "V-Sync", "False", DisplayKind::OnOffBool, "Remove trava artificial e reduz input lag").with_default("False"),
            rule("/Script/FortniteGame.FortGameUserSettings", "bMotionBlur", "Motion Blur", "False", DisplayKind::OnOffBool, "Mira mais nítida em giros rápidos").with_default("False"),
            rule("/Script/FortniteGame.FortGameUserSettings", "bShowGrass", "Grama", grass, DisplayKind::OnOffBool, "Aumenta FPS e melhora visibilidade de oponentes"),
            rule("ScalabilityGroups", "sg.ShadowQuality", "Sombras", shadow, DisplayKind::Tier03, "Desligar sombras gera o maior salto de FPS no Fortnite"),
            rule("ScalabilityGroups", "sg.EffectsQuality", "Efeitos", effects, DisplayKind::Tier03, "Evita engasgos em construções e explosões"),
            rule("ScalabilityGroups", "sg.ViewDistanceQuality", "Distância de Visão", view, DisplayKind::Tier03, "Equilibra renderização à distância com CPU/GPU"),
            rule("ScalabilityGroups", "sg.PostProcessQuality", "Pós-processamento", pp, DisplayKind::Tier03, "Reduz carga de GPU sem perder nitidez"),
        ];
        if low_gpu {
            rules.push(rule("/Script/FortniteGame.FortGameUserSettings", "ResolutionSizeX", "Largura da Resolução", "1280", DisplayKind::Raw, "720p em GPU integrada dobra a fluidez"));
            rules.push(rule("/Script/FortniteGame.FortGameUserSettings", "ResolutionSizeY", "Altura da Resolução", "720", DisplayKind::Raw, "Escala 720p ideal para iGPU"));
        }
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::IniSection,
            summary: if low_gpu {
                "Preset Fortnite para GPU integrada: 720p, sombras/grama/motion blur desligados e efeitos no mínimo para manter 1% Low estável.".into()
            } else {
                "Preset competitivo Fortnite: desliga V-Sync, Motion Blur, Sombras e Grama mantendo distância de visão equilibrada.".into()
            },
            rules,
        });
    }

    // 18. Red Dead Redemption 2 (system.xml — XmlValueAttr)
    if n.contains("red dead redemption 2") || n.contains("rdr2") {
        let p = Some(docs.join("Rockstar Games").join("Red Dead Redemption 2").join("Settings").join("system.xml"));
        let low_gpu = hw.is_integrated_or_low_end();
        let (vol, shadow, water, taa, fsr2) = if low_gpu {
            ("0", "0", "0", "1", "true")
        } else {
            match preset {
                Preset::Fps => ("0", "1", "0", "1", "true"),
                Preset::Quality => ("2", "2", "2", "2", "false"),
                Preset::Recommended => ("1", "2", "1", "2", "true"),
            }
        };
        let mut rules = vec![
            rule("", "vsync", "V-Sync", "0", DisplayKind::OnOff01, "Evita trava na metade dos Hz"),
            rule("", "tripleBuffered", "Buffer Triplo", "false", DisplayKind::OnOffBool, "Reduz latência de quadros"),
            rule("", "volumetricsQuality", "Qualidade Volumétrica", vol, DisplayKind::Tier03, "Iluminação/névoa volumétrica é o ajuste mais pesado do RDR2"),
            rule("", "shadowSoftShadows", "Sombras Suaves", shadow, DisplayKind::Tier03, "Mantém sombras naturais economizando bastante GPU"),
            rule("", "waterRefractionQuality", "Física/Refração da Água", water, DisplayKind::Tier03, "Evita quedas bruscas perto de rios e lagos"),
            rule("", "taa", "TAA", taa, DisplayKind::Tier03, "Suaviza folhagem sem borramento excessivo"),
            rule("", "fsr2Enabled", "AMD FSR 2", fsr2, DisplayKind::OnOffBool, "Aumenta bastante o FPS preservando nitidez em 1080p/1440p"),
        ];
        if low_gpu {
            rules.push(rule("", "screenWidth", "Largura da Resolução", "1280", DisplayKind::Raw, "720p reduz carga gráfica em GPU integrada"));
            rules.push(rule("", "screenHeight", "Altura da Resolução", "720", DisplayKind::Raw, "720p mantém fluidez jogável no RDR2"));
        }
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::XmlValueAttr,
            summary: "Calibra Volumétricos, Água e Sombras Suaves (os maiores vilões de FPS no RDR2), desliga V-Sync e ativa FSR 2.".into(),
            rules,
        });
    }

    // 19. Cyberpunk 2077 (UserSettings.json — JsonCyberpunk)
    if n.contains("cyberpunk 2077") || n.contains("cyberpunk") {
        let p = Some(local.join("CD Projekt Red").join("Cyberpunk 2077").join("UserSettings.json"));
        let low_gpu = hw.is_integrated_or_low_end();
        let (fog, clouds, shadows, crowd) = if low_gpu {
            ("Low", "Off", "Low", "Low")
        } else {
            match preset {
                Preset::Fps => ("Low", "Medium", "Low", "Low"),
                Preset::Quality => ("High", "High", "High", "High"),
                Preset::Recommended => ("Medium", "Medium", "Medium", "Medium"),
            }
        };
        let upscaler = if hw.is_nvidia() && !low_gpu {
            "DLSS"
        } else if hw.is_intel() && !low_gpu {
            "XeSS"
        } else {
            "FSR21"
        };
        let mut rules = vec![
            rule("", "VSync", "V-Sync", "false", DisplayKind::OnOffBool, "Evita trava artificial de quadros"),
            rule("", "MotionBlur", "Motion Blur", "Off", DisplayKind::OnOffText, "Imagem mais limpa em combate e direção"),
            rule("", "FilmGrain", "Granulação de Filme", "false", DisplayKind::OnOffBool, "Remove ruído artificial na imagem"),
            rule("", "VolumetricFogResolution", "Resolução de Névoa Volumétrica", fog, DisplayKind::Raw, "Maior ganho de FPS em Night City sem perder atmosfera"),
            rule("", "VolumetricCloudsQuality", "Nuvens Volumétricas", clouds, DisplayKind::Raw, "Economiza GPU mantendo o céu limpo"),
            rule("", "CascadedShadowsResolution", "Sombras em Cascata", shadows, DisplayKind::Raw, "Melhora estabilidade do 1% Low na cidade"),
            rule("", "CrowdDensity", "Densidade de Multidões", crowd, DisplayKind::Raw, "Alivia gargalo de CPU em áreas densas"),
            rule("", "ResolutionScaling", "Upscaling", upscaler, DisplayKind::Raw, "Usa o upscaler ideal para sua GPU"),
        ];
        if low_gpu {
            rules.push(rule("", "Resolution", "Resolução", "1280x720", DisplayKind::Raw, "720p com FSR 2 viabiliza gameplay fluida em iGPU"));
        }
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::JsonCyberpunk,
            summary: "Ajusta Névoa/Nuvens Volumétricas, Multidões e Upscaling (DLSS/FSR/XeSS) no UserSettings.json de Night City.".into(),
            rules,
        });
    }

    // 20. Elden Ring (GraphicsConfig.xml — XmlTextTag)
    if n.contains("elden ring") {
        let p = Some(roaming_dir().join("EldenRing").join("GraphicsConfig.xml"));
        let low_gpu = hw.is_integrated_or_low_end();
        let (shadow, vol, grass, ssao) = if low_gpu {
            ("LOW", "LOW", "LOW", "OFF")
        } else {
            match preset {
                Preset::Fps => ("MEDIUM", "LOW", "MEDIUM", "LOW"),
                Preset::Quality => ("HIGH", "HIGH", "HIGH", "HIGH"),
                Preset::Recommended => ("HIGH", "MEDIUM", "HIGH", "MEDIUM"),
            }
        };
        let mut rules = vec![
            rule("", "RayTracingQuality", "Ray Tracing", "OFF", DisplayKind::Raw, "Ray Tracing no Elden Ring derruba 1% Low sem ganho proporcional"),
            rule("", "ShadowQuality", "Qualidade das Sombras", shadow, DisplayKind::Raw, "Evita quedas em áreas abertas como Limgrave/Altus"),
            rule("", "VolumetricEffectQuality", "Efeitos Volumétricos", vol, DisplayKind::Raw, "Névoa volumétrica pesa muito em chefes e áreas abertas"),
            rule("", "GrassQuality", "Qualidade da Grama", grass, DisplayKind::Raw, "Mantém 60 FPS travados em campos extensos"),
            rule("", "SSAO", "Oclusão de Ambiente (SSAO)", ssao, DisplayKind::Raw, "Reduz custo em GPU"),
            rule("", "MotionBlur", "Motion Blur", "OFF", DisplayKind::Raw, "Mais nitidez em esquivas e combates"),
            rule("", "DepthOfField", "Profundidade de Campo", "OFF", DisplayKind::Raw, "Imagem mais limpa à distância"),
        ];
        if low_gpu {
            rules.push(rule("", "ScreenWidth", "Largura da Resolução", "1280", DisplayKind::Raw, "720p em GPU integrada evita quedas abaixo de 30 FPS"));
            rules.push(rule("", "ScreenHeight", "Altura da Resolução", "720", DisplayKind::Raw, "720p mantém estabilidade de combate"));
        }
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::XmlTextTag,
            summary: "Desliga Ray Tracing e Motion Blur e calibra Sombras, Grama e Volumétricos para travar 60 FPS estáveis nas Terras Intermédias.".into(),
            rules,
        });
    }

    // 21. Call of Duty / Warzone (s.1.0.cod*.txt0 / options.*.cst — SpaceKv)
    if n.contains("call of duty") || n.contains("warzone") || n.contains("black ops") || n.contains("modern warfare") {
        let p = find_cod_config(&docs);
        let low_gpu = hw.is_integrated_or_low_end();
        let (shadow, vol, render_scale) = if low_gpu {
            ("\"Very Low\"", "\"Low\"", "0.75")
        } else {
            match preset {
                Preset::Fps => ("\"Low\"", "\"Low\"", "1.00"),
                Preset::Quality => ("\"High\"", "\"High\"", "1.00"),
                Preset::Recommended => ("\"Normal\"", "\"Low\"", "1.00"),
            }
        };
        let reflex = if hw.is_nvidia() { "\"On + Boost\"" } else { "\"Off\"" };
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::SpaceKv,
            summary: "Preset competitivo Call of Duty / Warzone: V-Sync e Motion Blur desligados, Reflex ativo (NVIDIA) e sombras/volumétricos otimizados.".into(),
            rules: vec![
                rule("", "VSync:", "V-Sync", "\"false\"", DisplayKind::QuotedRaw, "Remove latência em trocas de tiro"),
                rule("", "WorldMotionBlur:", "Motion Blur de Mundo", "\"false\"", DisplayKind::QuotedRaw, "Clareza máxima ao girar a câmera"),
                rule("", "WeaponMotionBlur:", "Motion Blur de Arma", "\"false\"", DisplayKind::QuotedRaw, "Mira mais limpa"),
                rule("", "NvidiaReflex:", "NVIDIA Reflex", reflex, DisplayKind::QuotedRaw, "Reduz atraso da fila de renderização"),
                rule("", "ShadowMapResolution:", "Resolução de Sombras", shadow, DisplayKind::QuotedRaw, "Grande ganho de FPS em mapas grandes"),
                rule("", "VolumetricQuality:", "Qualidade Volumétrica", vol, DisplayKind::QuotedRaw, "Evita quedas em fumaça e iluminação dinâmica"),
                rule("", "ResolutionMultiplier:", "Escala de Renderização", render_scale, DisplayKind::Raw, if low_gpu { "Escala 75% garante fluidez em GPU integrada" } else { "Nitidez nativa 100%" }),
            ],
        });
    }

    // 22. Delta Force (UserSystemSettingHD.ini dentro da pasta de instalação)
    if n.contains("delta force") {
        let p = find_delta_force_config(game, &local);
        let low_gpu = hw.is_integrated_or_low_end();
        let (shadow, shadow_map, vol_fog, gi, refl, ao, particles, pp, shading, view_dist, tex, dof_ads) = if low_gpu {
            match preset {
                Preset::Quality => ("1", "1", "1", "1", "1", "1", "1", "1", "1", "2", "2", "False"),
                _ => ("0", "0", "0", "0", "0", "0", "0", "0", "0", "1", "1", "False"),
            }
        } else {
            match preset {
                Preset::Fps => (
                    "0", "1", "0", "0", "0", "0", "0", "0", "1", "2",
                    if hw.high_vram() { "3" } else { "2" },
                    "False",
                ),
                Preset::Quality => (
                    "3", "3", "2", "3", "3", "3", "3", "3", "4", "4",
                    if hw.high_vram() { "5" } else { "4" },
                    "True",
                ),
                Preset::Recommended => (
                    "1", "2", "1", "1", "1", "1", "1", "1", "2", "3",
                    if hw.high_vram() { "4" } else { "3" },
                    "False",
                ),
            }
        };
        const SEC: &str = "/Script/GPGlobalDefines.ClientVideoSettingHD";
        return Some(GameSpec {
            primary_path: p,
            secondary_path: None,
            format: TargetFormat::IniSection,
            summary: if low_gpu {
                "Preset Delta Force para GPU integrada: reduz Névoa Volumétrica, Iluminação Global, Sombras e Partículas para manter fluidez em combate.".into()
            } else {
                format!(
                    "Preset Delta Force para {} ({} Hz): alinha a taxa de atualização, desliga V-Sync e Motion Blur da arma e equilibra Névoa Volumétrica, Iluminação Global e Sombras para mais FPS e clareza competitiva.",
                    hw.gpu_name, hz
                )
            },
            rules: vec![
                rule(SEC, "RefreshRate", "Taxa de atualização", hz.to_string(), DisplayKind::Hz, "Alinha o jogo à taxa real do seu monitor"),
                rule(SEC, "VSync", "V-Sync", "False", DisplayKind::OnOffBool, "Elimina atraso de resposta em tiroteios").with_default("False"),
                rule(SEC, "bWeaponMotionBlur", "Desfoque da Arma", "False", DisplayKind::OnOffBool, "Mira mais nítida em giros rápidos").with_default("False"),
                rule(SEC, "bDepthOfFieldADS", "Desfoque ao Mirar (ADS)", dof_ads, DisplayKind::OnOffBool, "Remove borramento ao redor da mira para localizar inimigos").with_default("False"),
                rule(SEC, "VolumetricFogQuality", "Névoa Volumétrica", vol_fog, DisplayKind::DfTier05, "Um dos maiores ganhos de FPS e melhora a visibilidade à distância").with_default("0"),
                rule(SEC, "GIQuality", "Iluminação Global", gi, DisplayKind::DfTier05, "Alto custo em GPU; reduzir melhora muito o FPS médio e 1% Low").with_default("0"),
                rule(SEC, "ShadowQuality", "Sombras", shadow, DisplayKind::DfTier05, "Reduz carga pesada em mapas amplos e combate intenso"),
                rule(SEC, "ShadowMapResolution", "Mapa de Sombras", shadow_map, DisplayKind::DfTier05, "Economiza GPU e VRAM preservando a leitura do cenário"),
                rule(SEC, "ReflectionQuality", "Reflexos", refl, DisplayKind::DfTier05, "Alivia GPU em superfícies molhadas e metálicas"),
                rule(SEC, "AmbientOcclusionQuality", "Oclusão de Ambiente", ao, DisplayKind::DfTier05, "Economiza GPU com pouca diferença visual em movimento"),
                rule(SEC, "ParticleQuality", "Partículas", particles, DisplayKind::DfTier05, "Evita quedas bruscas de FPS em explosões e fumaça"),
                rule(SEC, "PostProcessQuality", "Pós-processamento", pp, DisplayKind::DfTier05, "Imagem mais limpa e menor custo por quadro"),
                rule(SEC, "ShadingQuality", "Sombreamento", shading, DisplayKind::DfTier05, "Equilibra fidelidade visual e estabilidade do frametime"),
                rule(SEC, "ViewDistanceLevel", "Distância de Visão", view_dist, DisplayKind::DfTier05, "Mantém inimigos e cobertura visíveis à longa distância").with_default("2"),
                rule(SEC, "TextureQuality", "Texturas", tex, DisplayKind::DfTier05, "Ajustado à VRAM disponível da sua placa").with_default("3"),
            ],
        });
    }

    // 23. The Legend of Zelda: Breath of the Wild — Zelda on PC (settings.ini)
    if n.contains("zelda") && !game.install_dir.trim().is_empty() {
        let ini = PathBuf::from(game.install_dir.trim()).join("settings.ini");
        if ini.exists() {
            let low_gpu = hw.is_integrated_or_low_end();
            let fps_target = if low_gpu {
                "60"
            } else {
                match preset {
                    Preset::Fps => {
                        if hz >= 180 { "240" } else if hz >= 120 { "144" } else { "120" }
                    }
                    Preset::Quality => {
                        if hz >= 120 { "120" } else { "60" }
                    }
                    Preset::Recommended => {
                        if hz >= 144 { "144" } else if hz >= 120 { "120" } else { "60" }
                    }
                }
            };
            let (shadows, aa, fg) = if low_gpu {
                ("0", "0", "0")
            } else {
                match preset {
                    Preset::Fps => ("0", "1", if hw.supports_frame_gen() { "1" } else { "0" }),
                    Preset::Quality => ("2", "2", "0"),
                    Preset::Recommended => ("1", "2", if hw.supports_frame_gen() && hz >= 144 { "1" } else { "0" }),
                }
            };
            return Some(GameSpec {
                primary_path: Some(ini),
                secondary_path: None,
                format: TargetFormat::IniSection,
                summary: format!(
                    "Preset Zelda on PC para {} ({} Hz): ativa fixação de threads da CPU, desliga V-Sync e ajusta FPS++, Sombras e FSR 3 Frame Generation.",
                    hw.gpu_name, hz
                ),
                rules: vec![
                    rule("Graphics", "FPSLimit", "Limite de FPS", fps_target, DisplayKind::Raw, "Aproveita a taxa real do seu monitor via FPS++"),
                    rule("Graphics", "VSync", "V-Sync", "0", DisplayKind::OnOff01, "Reduz atraso de resposta nos comandos"),
                    rule("Graphics", "PinThreads", "Fixação de Threads da CPU", "1", DisplayKind::OnOff01, "Dedica núcleos fixos para reduzir engasgos e elevar o 1% Low"),
                    rule("Graphics", "Shadows", "Sombras", shadows, DisplayKind::Tier03, "Equilibra fidelidade e carga em GPU"),
                    rule("Graphics", "AntiAliasing", "Anti-Aliasing", aa, DisplayKind::ZeldaAa, "Suaviza serrilhados preservando nitidez"),
                    rule("Graphics", "FrameGeneration", "Geração de Quadros (FSR 3)", fg, DisplayKind::ZeldaFg, "Multiplica fluidez em monitores de alta taxa de atualização"),
                ],
            });
        }
    }

    // 24. Minecraft Java Edition (SKlauncher / Prism / Modrinth / Oficial — options.txt)
    if (game.id.starts_with("minecraft:") || (n.contains("minecraft") && !n.contains("dungeons") && !n.contains("legends")))
        && find_minecraft_options(game).is_some()
    {
        let opt_path = find_minecraft_options(game);
        let low_gpu = hw.is_integrated_or_low_end();
        let (render_dist, sim_dist, shadows, particles, clouds) = if low_gpu {
            match preset {
                Preset::Fps => ("8", "6", "false", "2", "\"false\""),
                Preset::Quality => ("12", "8", "true", "1", "\"fast\""),
                Preset::Recommended => ("10", "8", "false", "1", "\"fast\""),
            }
        } else {
            match preset {
                Preset::Fps => ("12", "8", "false", "1", "\"fast\""),
                Preset::Quality => ("24", "16", "true", "0", "\"true\""),
                Preset::Recommended => ("16", "12", "true", "0", "\"true\""),
            }
        };
        return Some(GameSpec {
            primary_path: opt_path,
            secondary_path: None,
            format: TargetFormat::ColonKv,
            summary: format!(
                "Preset Minecraft Java para {} ({} Hz): desliga V-Sync, destrava FPS máximo e calibra distância de renderização, simulação, sombras de entidades, partículas e nuvens.",
                hw.gpu_name, hz
            ),
            rules: vec![
                rule("", "enableVsync", "V-Sync", "false", DisplayKind::OnOffBool, "Elimina atraso de resposta e destrava a taxa de quadros"),
                rule("", "maxFps", "FPS Máximo", "260", DisplayKind::McFps, "Destrava o limite de quadros do Minecraft Java (260 = Ilimitado)"),
                rule("", "renderDistance", "Distância de Renderização (Chunks)", render_dist, DisplayKind::Raw, "Principal fator de carga em CPU/GPU no Minecraft"),
                rule("", "simulationDistance", "Distância de Simulação", sim_dist, DisplayKind::Raw, "Reduz carga de ticks da CPU mantendo o mundo responsivo"),
                rule("", "entityShadows", "Sombras de Entidades", shadows, DisplayKind::OnOffBool, "Alivia CPU/GPU em bases com muitos mobs e fazendas"),
                rule("", "particles", "Partículas", particles, DisplayKind::McParticles, "Evita quedas de 1% Low em explosões, chuva e combates"),
                rule("", "renderClouds", "Nuvens", clouds, DisplayKind::McClouds, "Equilibra visual do céu e desempenho"),
            ],
        });
    }

    // 25. Fallback genérico para qualquer jogo Unreal Engine (GameUserSettings.ini)
    if let Some(ue_ini) = find_unreal_config(game, &local) {
        let low_gpu = hw.is_integrated_or_low_end();
        let (sg_shadow, sg_effects, sg_foliage, sg_pp) = if low_gpu {
            match preset {
                Preset::Fps => ("0", "0", "0", "0"),
                Preset::Quality => ("1", "1", "1", "1"),
                Preset::Recommended => ("0", "1", "0", "1"),
            }
        } else {
            match preset {
                Preset::Fps => ("1", "1", "1", "1"),
                Preset::Quality => ("3", "3", "3", "3"),
                Preset::Recommended => ("2", "2", "2", "2"),
            }
        };
        let mut rules = vec![
            rule("/Script/Engine.GameUserSettings", "bUseVSync", "V-Sync", "False", DisplayKind::OnOffBool, "Reduz latência e destrava a taxa de quadros").with_default("False"),
            rule("ScalabilityGroups", "sg.ShadowQuality", "Sombras", sg_shadow, DisplayKind::Tier03, "Alto impacto no FPS em jogos Unreal Engine"),
            rule("ScalabilityGroups", "sg.EffectsQuality", "Efeitos", sg_effects, DisplayKind::Tier03, "Reduz quedas em explosões e partículas"),
            rule("ScalabilityGroups", "sg.FoliageQuality", "Folhagem", sg_foliage, DisplayKind::Tier03, "Estabiliza o 1% Low em ambientes externos"),
            rule("ScalabilityGroups", "sg.PostProcessQuality", "Pós-processamento", sg_pp, DisplayKind::Tier03, "Menos custo de pós-processamento mantendo nitidez"),
        ];
        if low_gpu {
            let (rw, rh) = if matches!(preset, Preset::Quality) { ("1600", "900") } else { ("1280", "720") };
            rules.insert(0, rule("/Script/Engine.GameUserSettings", "ResolutionSizeX", "Largura da Resolução", rw, DisplayKind::Raw, "Reduz pixels renderizados em GPU integrada (720p/900p)"));
            rules.insert(1, rule("/Script/Engine.GameUserSettings", "ResolutionSizeY", "Altura da Resolução", rh, DisplayKind::Raw, "Reduz carga gráfica para ganhar FPS real em GPU integrada"));
        }
        return Some(GameSpec {
            primary_path: Some(ue_ini),
            secondary_path: None,
            format: TargetFormat::IniSection,
            summary: if low_gpu {
                "Detectado GameUserSettings.ini (Unreal Engine): ajusta resolução para 720p/900p e reduz sombras, efeitos e folhagem para GPU integrada.".into()
            } else {
                "Detectado GameUserSettings.ini (Unreal Engine): otimiza V-Sync, sombras, efeitos e folhagem.".into()
            },
            rules,
        });
    }

    None
}

/// Perfil universal do Windows + Runtime para qualquer jogo sem arquivo de configuração dedicado
/// (ou cujo arquivo ainda não foi criado): aplica preferências oficiais de GPU/DirectX/DPI no HKCU
/// e boost automático de prioridade de CPU, timer de 1 ms e energia enquanto o jogo estiver rodando.
fn build_windows_boost_spec(game: &Game, preset: Preset, hw: &HwProfile) -> GameSpec {
    let exe = crate::games::find_game_exe_for_boost(game)
        .map(|p| p.to_string_lossy().to_string());
    let (auto_hdr, fso_disable, cpu_prio, timer_res, power_boost) = match preset {
        Preset::Fps => ("0", "1", "high", "1ms", "high_perf"),
        Preset::Quality => ("1", "0", "above_normal", "default", "high_perf"),
        Preset::Recommended => ("0", "0", "above_normal", "1ms", "high_perf"),
    };

    let mut rules: Vec<Rule> = Vec::new();
    if exe.is_some() {
        rules.push(rule(
            "gpu_pref",
            "GpuPreference",
            "GPU de Alto Desempenho",
            "2",
            DisplayKind::GpuPref,
            "Força o Windows a renderizar este jogo diretamente na sua placa de vídeo principal",
        ));
        rules.push(rule(
            "gpu_pref",
            "SwapEffectUpgradeEnable",
            "Otimizações de Janela (Flip Model)",
            "1",
            DisplayKind::OnOff01,
            "Reduz latência e ativa taxa variável (VRR) em modo janela sem bordas",
        ));
        rules.push(rule(
            "gpu_pref",
            "AutoHDREnable",
            "Auto-HDR do Windows",
            auto_hdr,
            DisplayKind::OnOff01,
            "Evita pós-processamento extra quando o foco é latência mínima",
        ));
        rules.push(rule(
            "appcompat",
            "HIGHDPIAWARE",
            "Escala DPI Nativa (1:1)",
            "1",
            DisplayKind::OnOff01,
            "Evita borramento ou escala incorreta de resolução pelo Windows",
        ));
        rules.push(rule(
            "appcompat",
            "DISABLEDXMAXIMIZEDWINDOWEDMODE",
            "Otimizações de Tela Cheia",
            fso_disable,
            DisplayKind::FsoMode,
            "Modo Tela Cheia Direta reduz sobrecarga do compositor em perfil competitivo",
        ));
    }
    rules.push(rule(
        "runtime",
        "cpu_priority",
        "Prioridade de CPU em Jogo",
        cpu_prio,
        DisplayKind::CpuPriority,
        "Dá prioridade ao processo do jogo automaticamente quando ele estiver aberto",
    ));
    rules.push(rule(
        "runtime",
        "timer_resolution",
        "Precisão do Timer em Jogo",
        timer_res,
        DisplayKind::TimerRes,
        "Mantém resposta de 1 ms durante a partida e restaura ao fechar o jogo",
    ));
    rules.push(rule(
        "runtime",
        "power_boost",
        "Energia Turbo em Jogo",
        power_boost,
        DisplayKind::PowerBoost,
        "Garante plano Alto Desempenho enquanto o jogo roda, restaurando ao sair",
    ));

    GameSpec {
        primary_path: exe.as_ref().map(PathBuf::from),
        secondary_path: None,
        format: TargetFormat::WindowsGameBoost { exe_path: exe },
        summary: format!(
            "Otimização dedicada de sistema para {} ({} · {} Hz): configura GPU de Alto Desempenho, Flip Model/DPI nativo no Windows e boost automático de CPU/timer durante a partida.",
            game.name, hw.gpu_name, hw.refresh_hz
        ),
        rules,
    }
}

fn spec_config_exists(spec: &GameSpec) -> bool {
    match &spec.format {
        TargetFormat::RegistryHkcu(reg_path) => {
            RegKey::predef(HKEY_CURRENT_USER).open_subkey(reg_path).is_ok()
        }
        TargetFormat::WindowsGameBoost { .. } => true,
        _ => spec.primary_path.as_ref().is_some_and(|p| p.exists()),
    }
}

fn resolve_effective_spec(game: &Game, preset: Preset, hw: &HwProfile) -> GameSpec {
    if let Some(spec) = build_spec(game, preset, hw) {
        if spec_config_exists(&spec) {
            return spec;
        }
    }
    build_windows_boost_spec(game, preset, hw)
}

fn find_delta_force_config(game: &Game, local: &Path) -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    let rel_main = PathBuf::from("Game")
        .join("DeltaForce")
        .join("Saved")
        .join("Config")
        .join("WindowsClient")
        .join("UserSystemSettingHD.ini");
    let rel_sub = PathBuf::from("DeltaForce")
        .join("Saved")
        .join("Config")
        .join("WindowsClient")
        .join("UserSystemSettingHD.ini");
    let rel_saved = PathBuf::from("Saved")
        .join("Config")
        .join("WindowsClient")
        .join("UserSystemSettingHD.ini");
    let rel_bhd = PathBuf::from("DLC")
        .join("BlackHawkDown")
        .join("BHD")
        .join("Saved")
        .join("Config")
        .join("WindowsClient")
        .join("UserSystemSettingHD.ini");

    let mut primary_expected: Option<PathBuf> = None;
    if !game.install_dir.trim().is_empty() {
        let root = PathBuf::from(game.install_dir.trim());
        primary_expected = Some(root.join(&rel_main));
        cands.push(root.join(&rel_main));
        cands.push(root.join(&rel_sub));
        cands.push(root.join(&rel_saved));
        cands.push(root.join(&rel_bhd));
    }
    if let Some(exe) = &game.exe_path {
        let mut cur = PathBuf::from(exe);
        for _ in 0..5 {
            if let Some(parent) = cur.parent() {
                cands.push(parent.join(&rel_main));
                cands.push(parent.join(&rel_sub));
                cands.push(parent.join(&rel_saved));
                cur = parent.to_path_buf();
            } else {
                break;
            }
        }
    }
    cands.push(local.join(&rel_sub));
    cands.push(
        local
            .join("Delta Force")
            .join("Saved")
            .join("Config")
            .join("WindowsClient")
            .join("UserSystemSettingHD.ini"),
    );
    for steam_base in [
        r"C:\Program Files (x86)\Steam\steamapps\common\Delta Force",
        r"C:\Program Files\Steam\steamapps\common\Delta Force",
    ] {
        cands.push(PathBuf::from(steam_base).join(&rel_main));
    }

    first_existing(&cands).or(primary_expected)
}

fn find_unreal_config(game: &Game, local: &Path) -> Option<PathBuf> {
    let clean: String = game.name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if clean.len() >= 3 {
        let clean_low = clean.to_lowercase();
        if let Ok(rd) = fs::read_dir(local) {
            for entry in rd.flatten() {
                let dir_name = entry.file_name().to_string_lossy().to_string();
                let dir_clean: String = dir_name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                if dir_clean.len() < 3 {
                    continue;
                }
                let d_low = dir_clean.to_lowercase();
                if d_low == clean_low || (d_low.len() >= 5 && clean_low.contains(&d_low)) {
                    for sub in ["WindowsClient", "Windows", "WindowsNoEditor"] {
                        let cand = entry.path().join("Saved").join("Config").join(sub).join("GameUserSettings.ini");
                        if cand.exists() {
                            return Some(cand);
                        }
                    }
                }
            }
        }
    }
    // Alguns jogos Unreal armazenam Saved\Config dentro da própria pasta de instalação
    if !game.install_dir.trim().is_empty() {
        let root = PathBuf::from(game.install_dir.trim());
        let check_dir = |base: &Path| -> Option<PathBuf> {
            for sub in ["WindowsClient", "Windows", "WindowsNoEditor"] {
                let cand = base.join("Saved").join("Config").join(sub).join("GameUserSettings.ini");
                if cand.exists() {
                    return Some(cand);
                }
            }
            None
        };
        if let Some(found) = check_dir(&root) {
            return Some(found);
        }
        if let Ok(rd) = fs::read_dir(&root) {
            for e in rd.flatten() {
                let p = e.path();
                if !p.is_dir() {
                    continue;
                }
                if let Some(found) = check_dir(&p) {
                    return Some(found);
                }
                if e.file_name().to_string_lossy().eq_ignore_ascii_case("game") {
                    if let Ok(rd2) = fs::read_dir(&p) {
                        for e2 in rd2.flatten() {
                            if e2.path().is_dir() {
                                if let Some(found) = check_dir(&e2.path()) {
                                    return Some(found);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

// ---------- Dicas inteligentes baseadas na telemetria real ----------

fn build_telemetry_tips(sessions: &[Session], hw: &HwProfile) -> Vec<String> {
    let Some(latest) = sessions.iter().max_by(|a, b| a.started_at.cmp(&b.started_at)) else {
        return vec![format!(
            "Jogue uma sessão com o VONRYX aberto para receber diagnóstico personalizado de gargalo para sua {} ({} Hz).",
            hw.gpu_name, hw.refresh_hz
        )];
    };
    let m = &latest.metrics;
    let mut tips = Vec::new();
    let upscaler = if hw.is_nvidia() {
        "DLSS Qualidade"
    } else if hw.is_amd() {
        "AMD FSR Qualidade"
    } else {
        "Intel XeSS Qualidade"
    };

    if m.avg_fps > 0.0 && m.avg_fps < 35.0 {
        tips.push(format!(
            "FPS baixo na última sessão ({:.1} FPS médios · 1% Low {:.1}): reduza a resolução para 1280×720 (720p) com FSR 2 em Desempenho — isso corta mais de 55% da carga gráfica e pode dobrar a fluidez.",
            m.avg_fps, m.low1_fps
        ));
    } else if m.bottleneck.eq_ignore_ascii_case("GPU") || m.gpu_busy_pct.unwrap_or(0.0) >= 88.0 {
        tips.push(format!(
            "Gargalo em GPU ({:.0}%): ativar {upscaler} e reduzir Sombras/Névoa Volumétrica de Ultra para Alto gera o maior ganho de FPS.",
            m.gpu_busy_pct.unwrap_or(95.0)
        ));
    } else if m.bottleneck.eq_ignore_ascii_case("CPU") || (m.avg_fps > 0.0 && m.gpu_busy_pct.unwrap_or(100.0) < 75.0) {
        if hw.is_integrated_or_low_end() {
            tips.push("Em GPU integrada, reduzir a resolução (720p/900p) e desativar SSAO/sombras pesadas gera o maior salto real de FPS.".into());
        } else {
            tips.push("Gargalo em CPU: reduza Densidade de Multidões, Distância de Visão e Ray Tracing (que também pesa na CPU).".into());
        }
    } else {
        tips.push("Equilíbrio saudável entre CPU e GPU na última sessão medida.".into());
    }

    if m.avg_fps > 0.0 && m.low1_fps > 0.0 && (m.low1_fps / m.avg_fps) < 0.62 {
        tips.push(format!(
            "1% Low distante da média ({:.1} vs {:.1} FPS): reduzir sombras/folhagem ou limitar o FPS logo abaixo de {} Hz suaviza o frametime.",
            m.low1_fps, m.avg_fps, hw.refresh_hz
        ));
    }
    if m.stutters >= 15 {
        tips.push(format!(
            "{} stutters detectados: mantenha o jogo no SSD NVMe e evite extrapolar os {:.0} GB de VRAM em texturas/RT.",
            m.stutters, hw.vram_gb
        ));
    }
    if let Some(vram) = m.vram_max_gb {
        if hw.vram_gb > 0.0 && vram >= hw.vram_gb * 0.9 {
            tips.push(format!(
                "Pico de VRAM alto ({:.2} GB de {:.0} GB): reduza Texturas ou Ray Tracing em 1 nível para evitar engasgos.",
                vram, hw.vram_gb
            ));
        }
    }
    tips
}

// ---------- Backup helpers ----------

fn backup_dir_for(game_id: &str) -> PathBuf {
    let safe: String = game_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    store::dir("game_backups").join(safe)
}

pub fn load_backup_meta(game_id: &str) -> Option<GameBackupMeta> {
    let p = backup_dir_for(game_id).join("backup.json");
    serde_json::from_str(&fs::read_to_string(p).ok()?).ok()
}

/// Consome o rótulo automático pendente ("Depois · <Perfil>") quando a 1ª sessão pós-otimização é salva.
pub fn take_pending_after_label(game_id: &str) -> Option<String> {
    let mut meta = load_backup_meta(game_id)?;
    let lbl = meta.pending_after_label.take()?;
    if let Ok(json) = serde_json::to_string_pretty(&meta) {
        let _ = write_atomic(&backup_dir_for(game_id).join("backup.json"), &json);
    }
    Some(lbl)
}

pub fn list_optimized_profiles() -> BTreeMap<String, OptimizedGameProfile> {
    let root = store::dir("game_backups");
    let Ok(rd) = fs::read_dir(root) else {
        return BTreeMap::new();
    };
    let mut map = BTreeMap::new();
    for e in rd.flatten() {
        let meta_path = e.path().join("backup.json");
        let Ok(raw) = fs::read_to_string(meta_path) else { continue };
        let Ok(meta) = serde_json::from_str::<GameBackupMeta>(&raw) else { continue };
        map.insert(
            meta.game_id.clone(),
            OptimizedGameProfile {
                game_id: meta.game_id,
                preset: Preset::parse(&meta.applied_preset).as_str().into(),
                applied_at: meta.applied_at,
            },
        );
    }
    map
}

pub fn list_optimized_game_ids() -> Vec<String> {
    list_optimized_profiles().into_keys().collect()
}

fn is_game_running(game: &Game) -> bool {
    let Ok(mut sys) = System::new() else {
        return false;
    };
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    let dir_low = game.install_dir.to_lowercase();
    let dir_clean = dir_low.trim_end_matches('\\');
    let exe_target = game.exe_path.as_ref().map(|e| e.to_lowercase());
    for p in sys.processes().values() {
        let Some(exe) = p.exe() else { continue };
        let exe_low = exe.to_string_lossy().to_lowercase();
        if let Some(ref target) = exe_target {
            if &exe_low == target {
                return true;
            }
        } else if dir_clean.len() > 3 && exe_low.starts_with(&format!("{dir_clean}\\")) {
            let name = p.name().to_string_lossy().to_lowercase();
            if !name.contains("launcher") && !name.contains("crash") && !name.contains("updater") {
                return true;
            }
        }
    }
    false
}

// ---------- API Pública ----------

/// Escolhe a melhor opção inicial para um jogo específico considerando sessões já medidas,
/// classe de hardware (GPU/VRAM/Hz) e perfil/gêneros do jogo.
fn pick_best_preset(game: &Game, hw: &HwProfile, sessions: &[Session]) -> (Preset, String) {
    let n = game.name.to_lowercase();
    let genres_low: Vec<String> = game.genres.iter().map(|g| g.to_lowercase()).collect();
    let has_genre = |needles: &[&str]| {
        genres_low
            .iter()
            .any(|g| needles.iter().any(|needle| g.contains(needle)))
    };

    // 1. Se já houve sessão medida com FPS baixo (< 55 FPS reais), prioriza Máximo FPS imediatamente
    if let Some(latest) = sessions.iter().max_by(|a, b| a.started_at.cmp(&b.started_at)) {
        let measured = latest.metrics.gameplay_avg_fps.unwrap_or(latest.metrics.avg_fps);
        if latest.metrics.frames > 0 && measured > 0.0 && measured < 55.0 {
            return (
                Preset::Fps,
                format!(
                    "Na última sessão o jogo ficou em {:.0} FPS — Máximo FPS é a melhor opção para ganhar fluidez imediata.",
                    measured
                ),
            );
        }
    }

    // 2. GPU integrada ou baixa VRAM (< 5,5 GB): Máximo FPS garante jogabilidade fluida em qualquer título
    if hw.is_integrated_or_low_end() {
        return (
            Preset::Fps,
            format!(
                "Melhor opção para {} — prioriza FPS estável e evita travamentos em qualquer cena.",
                hw.gpu_name
            ),
        );
    }

    // 3. Jogos competitivos, FPS multiplayer, esports, battle royale e luta
    const COMPETITIVE_TITLES: &[&str] = &[
        "counter-strike", "cs2", "cs:go", "valorant", "fortnite", "apex legends",
        "delta force", "call of duty", "warzone", "modern warfare", "black ops",
        "battlefield", "battlebit", "rainbow six", "overwatch", "pubg",
        "marvel rivals", "the finals", "escape from tarkov", "tarkov",
        "hunt: showdown", "insurgency", "hell let loose", "squad", "ready or not",
        "xdefiant", "halo infinite", "deadlock", "splitgate", "rocket league",
        "quake", "titanfall", "destiny", "rust", "dayz", "paladins",
        "league of legends", "dota", "smite", "street fighter", "tekken",
        "mortal kombat", "guilty gear", "ea sports fc", "fifa", "f1 2",
        "iracing", "assetto corsa", "forza motorsport",
    ];
    let is_competitive_title = COMPETITIVE_TITLES.iter().any(|k| n.contains(k));
    let is_competitive_genre = has_genre(&["competitiv", "esport", "battle royale", "luta", "fighting"]);

    if is_competitive_title || is_competitive_genre {
        return (
            Preset::Fps,
            format!(
                "Melhor opção para jogos competitivos: maximiza o FPS, firma o 1% Low e reduz a latência nos {} Hz do seu monitor.",
                hw.refresh_hz
            ),
        );
    }

    // 4. Títulos exigentes de mundo aberto, RT pesado, co-op tático e MMORPG: Equilibrado é o ponto ideal
    const BALANCED_HEAVY_TITLES: &[&str] = &[
        "cyberpunk", "alan wake", "starfield", "crimson desert", "stalker",
        "s.t.a.l.k.e.r", "black myth", "wukong", "indiana jones", "dragon's dogma",
        "dragons dogma", "monster hunter wilds", "grand theft auto v", "gta v",
        "the division", "ghost recon", "diablo", "new world", "hogwarts legacy",
    ];
    if BALANCED_HEAVY_TITLES.iter().any(|k| n.contains(k)) {
        return (
            Preset::Recommended,
            format!(
                "Melhor opção para este jogo na sua {} ({} Hz): visual rico mantendo frametime estável em áreas pesadas.",
                hw.gpu_name, hw.refresh_hz
            ),
        );
    }

    // 5. Jogos single-player cinematográficos, aventura e RPG
    const STORY_QUALITY_TITLES: &[&str] = &[
        "witcher", "red dead", "zelda", "tomb raider", "assassin's creed",
        "assassins creed", "elden ring", "dark souls", "sekiro", "god of war",
        "horizon", "ghost of tsushima", "last of us", "baldur's gate",
        "spider-man", "resident evil", "silent hill", "hellblade", "skyrim",
        "fallout", "kingdom come", "plague tale", "death stranding",
        "final fantasy", "persona", "expedition 33", "metaphor", "uncharted",
        "detroit", "mafia", "metro", "control", "bioshock", "dishonored",
        "prey", "subnautica", "hollow knight", "ori ", "hades", "xiii",
        "minecraft dungeons", "star wars jedi", "dragon age", "mass effect",
    ];
    let is_story_title = STORY_QUALITY_TITLES.iter().any(|k| n.contains(k));
    let is_multiplayer_genre = has_genre(&["mmo", "multijogador", "multiplayer", "co-op", "tiro", "shooter", "fps"]);
    let is_story_genre = !is_multiplayer_genre
        && has_genre(&["rpg", "aventura", "adventure", "história", "story", "plataforma", "platform", "puzzle"]);

    if is_story_title || is_story_genre {
        if hw.high_vram() {
            return (
                Preset::Quality,
                format!(
                    "Aventura focada em imersão: sua {} ({:.0} GB VRAM) tem folga para priorizar fidelidade visual com frametime suave.",
                    hw.gpu_name, hw.vram_gb
                ),
            );
        }
        return (
            Preset::Recommended,
            format!(
                "Equilíbrio ideal para sua {}: alta fidelidade visual mantendo fluidez constante.",
                hw.gpu_name
            ),
        );
    }

    // 6. Jogos de tiro/ação rápida identificados por gênero dos metadados em monitor high-Hz
    if has_genre(&["tiro", "shooter", "fps"]) && hw.refresh_hz >= 144 {
        return (
            Preset::Fps,
            format!(
                "Jogo de tiro em monitor de {} Hz: Máximo FPS entrega mira mais responsiva e 1% Low firme.",
                hw.refresh_hz
            ),
        );
    }

    // 7. Padrão equilibrado para ação, corrida, sandbox e demais títulos
    (
        Preset::Recommended,
        format!(
            "Equilíbrio ideal para este jogo na sua {} ({} Hz): alta fluidez sem abrir mão da qualidade visual.",
            hw.gpu_name, hw.refresh_hz
        ),
    )
}

fn evaluate_spec(game: &Game, spec: &GameSpec, preset: Preset, hw: &HwProfile, sessions: &[Session]) -> GameOptimizationPlan {
    let backup = load_backup_meta(&game.id);
    let telemetry_tips = build_telemetry_tips(sessions, hw);
    let (recommended_preset, recommended_reason) = pick_best_preset(game, hw, sessions);

    let (config_found, config_path, primary_text, secondary_text) = match &spec.format {
        TargetFormat::RegistryHkcu(reg_path) => {
            let exists = RegKey::predef(HKEY_CURRENT_USER).open_subkey(reg_path).is_ok();
            (exists, Some(format!("HKCU\\{reg_path}")), String::new(), String::new())
        }
        TargetFormat::WindowsGameBoost { exe_path } => {
            let label = exe_path
                .clone()
                .unwrap_or_else(|| format!("Boost Windows · {}", game.name));
            (true, Some(label), String::new(), String::new())
        }
        _ => {
            let found = spec.primary_path.as_ref().is_some_and(|p| p.exists());
            let p_txt = spec
                .primary_path
                .as_ref()
                .and_then(|p| fs::read_to_string(p).ok())
                .unwrap_or_default();
            let s_txt = spec
                .secondary_path
                .as_ref()
                .and_then(|p| fs::read_to_string(p).ok())
                .unwrap_or_default();
            (
                found,
                spec.primary_path.as_ref().map(|p| p.to_string_lossy().to_string()),
                p_txt,
                s_txt,
            )
        }
    };

    let rt_boost = if matches!(spec.format, TargetFormat::WindowsGameBoost { .. }) {
        load_runtime_boost(&game.id)
    } else {
        None
    };

    let mut changes = Vec::new();
    for r in &spec.rules {
        let cur_raw = if r.secondary_file {
            read_space_kv(&secondary_text, r.key)
        } else if !config_found {
            None
        } else {
            match &spec.format {
                TargetFormat::IniSection => read_ini_key(&primary_text, r.section, r.key),
                TargetFormat::XmlValueAttr => read_xml_value_attr(&primary_text, r.key),
                TargetFormat::XmlTextTag => read_xml_text_tag(&primary_text, r.key),
                TargetFormat::XmlCrimsonDesert => read_crimson_xml(&primary_text, r.key, r.section),
                TargetFormat::SpaceKv => read_space_kv(&primary_text, r.key),
                TargetFormat::QuotedSpaceKv => read_quoted_space_kv(&primary_text, r.key),
                TargetFormat::ValveKv => read_valve_kv(&primary_text, r.key),
                TargetFormat::JsonCyberpunk => read_cyberpunk_json(&primary_text, r.key),
                TargetFormat::LuaTableCfg => read_lua_cfg(&primary_text, r.key),
                TargetFormat::ColonKv => read_colon_kv(&primary_text, r.key),
                TargetFormat::RegistryHkcu(reg_path) => read_hkcu_dword(reg_path, r.key),
                TargetFormat::WindowsGameBoost { exe_path } => match r.section {
                    "gpu_pref" => exe_path
                        .as_deref()
                        .and_then(|exe| read_hkcu_str(DX_GPU_PREF_PATH, exe))
                        .and_then(|raw| read_dx_pref_token(&raw, r.key)),
                    "appcompat" => Some(
                        exe_path
                            .as_deref()
                            .and_then(|exe| read_hkcu_str(APPCOMPAT_LAYERS_PATH, exe))
                            .map(|raw| read_appcompat_flag(&raw, r.key))
                            .unwrap_or_else(|| "0".into()),
                    ),
                    "runtime" => rt_boost.as_ref().and_then(|b| {
                        let v = match r.key {
                            "cpu_priority" => b.cpu_priority.as_str(),
                            "timer_resolution" => b.timer_resolution.as_str(),
                            "power_boost" => b.power_boost.as_str(),
                            _ => "",
                        };
                        (!v.is_empty()).then(|| v.to_string())
                    }),
                    _ => None,
                },
            }
        };
        let effective_cur = cur_raw
            .as_deref()
            .or_else(|| if config_found { r.implicit_default } else { None });
        let changed = !values_equal(effective_cur, &r.target_raw);
        changes.push(SettingDiff {
            key: r.key.to_string(),
            label: r.label.to_string(),
            current: format_raw(effective_cur, r.display_kind),
            target: r.target_display.clone(),
            reason: r.reason.to_string(),
            changed,
        });
    }

    let pending_changes = changes.iter().filter(|c| c.changed).count();
    GameOptimizationPlan {
        game_id: game.id.clone(),
        preset: preset.as_str().into(),
        supported: true,
        config_found,
        config_path,
        profile_name: format!("{} · {} · {} Hz", preset.label_pt(), hw.gpu_name, hw.refresh_hz),
        summary: spec.summary.clone(),
        changes,
        pending_changes,
        has_backup: backup.is_some(),
        applied_preset: backup.as_ref().map(|b| b.applied_preset.clone()),
        applied_at: backup.as_ref().map(|b| b.applied_at.clone()),
        recommended_preset: recommended_preset.as_str().into(),
        recommended_reason,
        telemetry_tips,
    }
}

pub fn get_plan(game: &Game, preset_str: &str, sessions: &[Session]) -> GameOptimizationPlan {
    let diag = store::load_diagnosis();
    let hw = HwProfile::from_diag(diag.as_ref());
    let preset = if preset_str.trim().is_empty() || preset_str.eq_ignore_ascii_case("auto") {
        load_backup_meta(&game.id)
            .map(|b| Preset::parse(&b.applied_preset))
            .unwrap_or_else(|| pick_best_preset(game, &hw, sessions).0)
    } else {
        Preset::parse(preset_str)
    };
    let spec = resolve_effective_spec(game, preset, &hw);
    evaluate_spec(game, &spec, preset, &hw, sessions)
}

fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Falha ao criar pasta {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("vonryx.tmp");
    fs::write(&tmp, content).map_err(|e| format!("Falha ao gravar {}: {e}", path.display()))?;
    if fs::rename(&tmp, path).is_err() {
        // Fallback se rename cruzar partição ou houver lock momentâneo
        fs::write(path, content).map_err(|e| format!("Falha ao atualizar {}: {e}", path.display()))?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

pub fn apply_optimization(game: &Game, preset_str: &str, sessions: &[Session]) -> Result<GameOptimizeOutcome, String> {
    if is_game_running(game) {
        return Err(format!("Feche {} antes de otimizar o jogo.", game.name));
    }
    let preset = Preset::parse(preset_str);
    let diag = store::load_diagnosis();
    let hw = HwProfile::from_diag(diag.as_ref());
    let spec = resolve_effective_spec(game, preset, &hw);

    let bdir = backup_dir_for(&game.id);
    fs::create_dir_all(&bdir).map_err(|e| e.to_string())?;
    let existing_backup = load_backup_meta(&game.id);
    let mut new_files: Vec<FileBackupEntry> = Vec::new();
    let mut new_regs: Vec<RegBackupEntry> = Vec::new();
    let mut new_reg_strs: Vec<RegStrBackupEntry> = Vec::new();
    let mut had_runtime_boost = false;
    let mut prev_runtime_boost: Option<GameRuntimeBoost> = None;

    match &spec.format {
        TargetFormat::WindowsGameBoost { exe_path } => {
            if let Some(exe) = exe_path {
                let dx_rules: Vec<&Rule> = spec.rules.iter().filter(|r| r.section == "gpu_pref").collect();
                if !dx_rules.is_empty() {
                    let prev = read_hkcu_str(DX_GPU_PREF_PATH, exe);
                    if existing_backup.is_none() {
                        new_reg_strs.push(RegStrBackupEntry {
                            path: DX_GPU_PREF_PATH.into(),
                            name: exe.clone(),
                            previous: prev.clone(),
                        });
                    }
                    let mut val = prev.unwrap_or_default();
                    for r in dx_rules {
                        val = patch_dx_pref_token(&val, r.key, &r.target_raw);
                    }
                    write_hkcu_str(DX_GPU_PREF_PATH, exe, Some(&val))?;
                }
                let compat_rules: Vec<&Rule> = spec.rules.iter().filter(|r| r.section == "appcompat").collect();
                if !compat_rules.is_empty() {
                    let prev = read_hkcu_str(APPCOMPAT_LAYERS_PATH, exe);
                    if existing_backup.is_none() {
                        new_reg_strs.push(RegStrBackupEntry {
                            path: APPCOMPAT_LAYERS_PATH.into(),
                            name: exe.clone(),
                            previous: prev.clone(),
                        });
                    }
                    let mut val = prev.unwrap_or_default();
                    for r in compat_rules {
                        val = patch_appcompat_flag(&val, r.key, r.target_raw == "1");
                    }
                    write_hkcu_str(APPCOMPAT_LAYERS_PATH, exe, (!val.is_empty()).then_some(val.as_str()))?;
                }
            }
            let rt_rules: Vec<&Rule> = spec.rules.iter().filter(|r| r.section == "runtime").collect();
            if !rt_rules.is_empty() {
                if existing_backup.is_none() {
                    had_runtime_boost = true;
                    prev_runtime_boost = load_runtime_boost(&game.id);
                }
                let mut boost = load_runtime_boost(&game.id).unwrap_or_default();
                for r in rt_rules {
                    match r.key {
                        "cpu_priority" => boost.cpu_priority = r.target_raw.clone(),
                        "timer_resolution" => boost.timer_resolution = r.target_raw.clone(),
                        "power_boost" => boost.power_boost = r.target_raw.clone(),
                        _ => {}
                    }
                }
                save_runtime_boost(&game.id, Some(boost))?;
            }
        }
        TargetFormat::RegistryHkcu(reg_path) => {
            if RegKey::predef(HKEY_CURRENT_USER).open_subkey(reg_path).is_err() {
                return Err("Abra o jogo ao menos uma vez para ele criar as configurações iniciais antes de otimizar.".into());
            }
            for r in &spec.rules {
                let prev = RegKey::predef(HKEY_CURRENT_USER)
                    .open_subkey(reg_path)
                    .ok()
                    .and_then(|k| k.get_value::<u32, _>(r.key).ok());
                if existing_backup.is_none() {
                    new_regs.push(RegBackupEntry {
                        path: reg_path.clone(),
                        name: r.key.into(),
                        previous: prev,
                    });
                }
                let val: u32 = r
                    .target_raw
                    .parse()
                    .map_err(|_| format!("Valor inválido para {}", r.key))?;
                write_hkcu_dword(reg_path, r.key, Some(val))?;
            }
        }
        _ => {
            let primary = spec
                .primary_path
                .as_ref()
                .ok_or("Caminho de configuração do jogo não encontrado")?;
            if !primary.exists() {
                return Err(format!(
                    "Abra {} uma vez para calibrar o perfil antes de otimizar.",
                    game.name
                ));
            }
            let mut primary_text = fs::read_to_string(primary)
                .map_err(|e| format!("Falha ao ler {}: {e}", primary.display()))?;

            // Salva backup imutável do arquivo original antes da 1ª alteração
            if existing_backup.is_none() {
                fs::copy(primary, bdir.join("primary.bak"))
                    .map_err(|e| format!("Falha ao criar backup original: {e}"))?;
                new_files.push(FileBackupEntry {
                    original_path: primary.to_string_lossy().to_string(),
                    backup_filename: "primary.bak".into(),
                    existed: true,
                });
            }

            for r in spec.rules.iter().filter(|r| !r.secondary_file) {
                primary_text = match &spec.format {
                    TargetFormat::IniSection => patch_ini_key(&primary_text, r.section, r.key, &r.target_raw),
                    TargetFormat::XmlValueAttr => patch_xml_value_attr(&primary_text, r.key, &r.target_raw),
                    TargetFormat::XmlTextTag => patch_xml_text_tag(&primary_text, r.key, &r.target_raw),
                    TargetFormat::XmlCrimsonDesert => patch_crimson_xml(&primary_text, r.key, r.section, &r.target_raw),
                    TargetFormat::SpaceKv => patch_space_kv(&primary_text, r.key, &r.target_raw),
                    TargetFormat::QuotedSpaceKv => patch_quoted_space_kv(&primary_text, r.key, &r.target_raw),
                    TargetFormat::ValveKv => patch_valve_kv(&primary_text, r.key, &r.target_raw),
                    TargetFormat::JsonCyberpunk => patch_cyberpunk_json(&primary_text, r.key, &r.target_raw),
                    TargetFormat::LuaTableCfg => patch_lua_cfg(&primary_text, r.key, &r.target_raw),
                    TargetFormat::ColonKv => patch_colon_kv(&primary_text, r.key, &r.target_raw),
                    TargetFormat::RegistryHkcu(_) | TargetFormat::WindowsGameBoost { .. } => primary_text,
                };
            }
            write_atomic(primary, &primary_text)?;

            // Arquivo secundário opcional (ex.: user.cfg do BF6)
            let sec_rules: Vec<&Rule> = spec.rules.iter().filter(|r| r.secondary_file).collect();
            if !sec_rules.is_empty() {
                if let Some(sec_path) = &spec.secondary_path {
                    let existed = sec_path.exists();
                    if existing_backup.is_none() {
                        if existed {
                            let _ = fs::copy(sec_path, bdir.join("secondary.bak"));
                        }
                        new_files.push(FileBackupEntry {
                            original_path: sec_path.to_string_lossy().to_string(),
                            backup_filename: "secondary.bak".into(),
                            existed,
                        });
                    }
                    let mut sec_text = if existed {
                        fs::read_to_string(sec_path).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    for r in sec_rules {
                        sec_text = patch_space_kv(&sec_text, r.key, &r.target_raw);
                    }
                    write_atomic(sec_path, &sec_text)?;
                }
            }
        }
    }

    // Fluxo automático "Antes → Depois": rotula a última sessão sem rótulo como "Antes" e
    // prepara o rótulo "Depois · <Perfil>" para a próxima sessão medida deste jogo.
    if let Some(latest) = sessions.iter().max_by(|a, b| a.started_at.cmp(&b.started_at)) {
        if latest.label.trim().is_empty() {
            let _ = store::set_session_label(&latest.id, "Antes");
        }
    }
    let after_lbl = Some(format!("Depois · {}", preset.label_pt()));

    let now = chrono::Local::now().to_rfc3339();
    let meta = match existing_backup {
        Some(mut prev) => {
            prev.applied_preset = preset.as_str().into();
            prev.applied_at = now;
            prev.pending_after_label = after_lbl;
            prev
        }
        None => GameBackupMeta {
            game_id: game.id.clone(),
            game_name: game.name.clone(),
            applied_preset: preset.as_str().into(),
            applied_at: now,
            files: new_files,
            reg_entries: new_regs,
            reg_str_entries: new_reg_strs,
            had_runtime_boost,
            prev_runtime_boost,
            pending_after_label: after_lbl,
        },
    };
    let meta_json = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
    write_atomic(&bdir.join("backup.json"), &meta_json)?;

    let plan = get_plan(game, preset.as_str(), sessions);
    Ok(GameOptimizeOutcome {
        plan,
        message: format!(
            "Otimização '{}' aplicada em {}! Jogue agora para comparar seu FPS.",
            preset.label_pt(),
            game.name
        ),
    })
}

pub fn revert_optimization(game: &Game, preset_str: &str, sessions: &[Session]) -> Result<GameOptimizeOutcome, String> {
    if is_game_running(game) {
        return Err(format!("Feche {} antes de reverter a configuração.", game.name));
    }
    let bdir = backup_dir_for(&game.id);
    let meta = load_backup_meta(&game.id)
        .ok_or("Nenhum backup encontrado para este jogo")?;

    for f in &meta.files {
        let target = PathBuf::from(&f.original_path);
        if f.existed {
            let bak = bdir.join(&f.backup_filename);
            if bak.exists() {
                fs::copy(&bak, &target)
                    .map_err(|e| format!("Falha ao restaurar {}: {e}", target.display()))?;
            }
        } else if target.exists() {
            let _ = fs::remove_file(&target);
        }
    }
    for r in &meta.reg_entries {
        write_hkcu_dword(&r.path, &r.name, r.previous)?;
    }
    for r in &meta.reg_str_entries {
        write_hkcu_str(&r.path, &r.name, r.previous.as_deref())?;
    }
    if meta.had_runtime_boost {
        save_runtime_boost(&game.id, meta.prev_runtime_boost.clone())?;
    }

    let _ = fs::remove_dir_all(&bdir);
    let plan = get_plan(game, preset_str, sessions);
    Ok(GameOptimizeOutcome {
        plan,
        message: format!("Padrão original de {} restaurado com sucesso!", game.name),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_ini_xml_lua_space_and_quoted_cleanly() {
        // INI
        let ini = "[Graphics]\nRefreshRate=60\nVSyncMode=1\n";
        let ini2 = patch_ini_key(ini, "Graphics", "RefreshRate", "200");
        assert_eq!(read_ini_key(&ini2, "Graphics", "RefreshRate").as_deref(), Some("200"));
        assert_eq!(read_ini_key(&ini2, "Graphics", "VSyncMode").as_deref(), Some("1"));

        // XML value attr (GTA V)
        let xml = "<Settings>\n  <graphics>\n    <ShadowQuality value=\"3\" />\n  </graphics>\n</Settings>\n";
        let xml2 = patch_xml_value_attr(xml, "ShadowQuality", "2");
        assert_eq!(read_xml_value_attr(&xml2, "ShadowQuality").as_deref(), Some("2"));

        // Crimson Desert XML
        let cd = "<OptionStringVector Name=\"_enableVsync\" _value=\"On\"/>\n<EnumSelectResolutionScale Name=\"_upscaleResolution\" _select=\"AA\"/>\n";
        let cd2 = patch_crimson_xml(cd, "_enableVsync", "_value", "Off");
        let cd3 = patch_crimson_xml(&cd2, "_upscaleResolution", "_select", "Quality");
        assert_eq!(read_crimson_xml(&cd3, "_enableVsync", "_value").as_deref(), Some("Off"));
        assert_eq!(read_crimson_xml(&cd3, "_upscaleResolution", "_select").as_deref(), Some("Quality"));

        // Space KV (Frostbite)
        let bf = "GstRender.FullscreenRefreshRate 60.000000\nGstRender.VSyncMode 1\n";
        let bf2 = patch_space_kv(bf, "GstRender.FullscreenRefreshRate", "200.000000");
        assert_eq!(read_space_kv(&bf2, "GstRender.FullscreenRefreshRate").as_deref(), Some("200.000000"));

        // Quoted Space KV (Diablo IV)
        let d4 = "LimitForegroundFPS \"1\"\nShadowQuality \"3\"\n";
        let d4_2 = patch_quoted_space_kv(d4, "LimitForegroundFPS", "0");
        assert_eq!(read_quoted_space_kv(&d4_2, "LimitForegroundFPS").as_deref(), Some("0"));

        // Lua table (Division)
        let div = "{\n\tfog = 5,\n\t[\"chromatic aberration\"] = true,\n}\n";
        let div2 = patch_lua_cfg(div, "chromatic aberration", "false");
        let div3 = patch_lua_cfg(&div2, "fog", "3");
        assert_eq!(read_lua_cfg(&div3, "chromatic aberration").as_deref(), Some("false"));
        assert_eq!(read_lua_cfg(&div3, "fog").as_deref(), Some("3"));
    }

    #[test]
    fn reads_real_installed_games_plans_without_mutating() {
        let games = crate::games::detect_all();
        let sessions = store::load_sessions();
        let mut supported_found = 0usize;
        for g in &games {
            let gs: Vec<Session> = sessions.iter().filter(|s| s.game_id == g.id).cloned().collect();
            let plan = get_plan(g, "recommended", &gs);
            assert!(
                plan.supported && plan.config_found && !plan.changes.is_empty(),
                "Todo jogo deve ter perfil de otimização ativo: {} (supported={}, found={}, changes={})",
                g.name,
                plan.supported,
                plan.config_found,
                plan.changes.len()
            );
            supported_found += 1;
            println!(
                "[OK] {} -> {} ({}/{} ajustes pendentes)",
                g.name,
                plan.config_path.as_deref().unwrap_or(""),
                plan.pending_changes,
                plan.changes.len()
            );
        }
        assert_eq!(supported_found, games.len());
    }

    #[test]
    fn windows_boost_tokens_and_appcompat_patch_preserve_existing_values() {
        let raw = "AppStatus=4;GpuPreference=1;";
        let p1 = patch_dx_pref_token(raw, "GpuPreference", "2");
        let p2 = patch_dx_pref_token(&p1, "SwapEffectUpgradeEnable", "1");
        assert_eq!(read_dx_pref_token(&p2, "AppStatus").as_deref(), Some("4"));
        assert_eq!(read_dx_pref_token(&p2, "GpuPreference").as_deref(), Some("2"));
        assert_eq!(read_dx_pref_token(&p2, "SwapEffectUpgradeEnable").as_deref(), Some("1"));

        let c1 = patch_appcompat_flag("~ RUNASADMIN", "HIGHDPIAWARE", true);
        assert_eq!(read_appcompat_flag(&c1, "RUNASADMIN"), "1");
        assert_eq!(read_appcompat_flag(&c1, "HIGHDPIAWARE"), "1");
        let c2 = patch_appcompat_flag(&c1, "HIGHDPIAWARE", false);
        assert_eq!(c2, "~ RUNASADMIN");
        assert_eq!(patch_appcompat_flag("~ HIGHDPIAWARE", "HIGHDPIAWARE", false), "");

        // Qualquer jogo desconhecido deve receber perfil universal Windows + Runtime
        let unknown = Game {
            id: "custom:unknown_999".into(),
            name: "Jogo Desconhecido 3000".into(),
            launcher: "Manual".into(),
            install_dir: String::new(),
            installed: true,
            cover_url: None,
            hero_url: None,
            square_url: None,
            exe_path: None,
            launch_args: Vec::new(),
            custom: true,
            genres: Vec::new(),
            developer: None,
            release_year: None,
            playtime_mins: 0,
        };
        let plan = get_plan(&unknown, "fps", &[]);
        assert!(plan.supported && plan.config_found);
        assert!(plan.changes.iter().any(|c| c.key == "cpu_priority" && c.target == "Alta"));
        assert!(plan.changes.iter().any(|c| c.key == "timer_resolution"));
    }

    #[test]
    fn witcher3_disables_frame_gen_and_scales_down_on_igpu() {
        let igpu = HwProfile {
            vendor: "Intel".into(),
            gpu_name: "Intel(R) UHD Graphics 770".into(),
            vram_gb: 2.0,
            threads: 12,
            refresh_hz: 75,
        };
        assert!(igpu.is_integrated_or_low_end());
        assert!(!igpu.supports_frame_gen());

        let w3 = Game {
            id: "steam:292030".into(),
            name: "The Witcher 3: Wild Hunt".into(),
            launcher: "Steam".into(),
            install_dir: String::new(),
            installed: true,
            cover_url: None,
            hero_url: None,
            square_url: None,
            exe_path: None,
            launch_args: Vec::new(),
            custom: false,
            genres: Vec::new(),
            developer: None,
            release_year: None,
            playtime_mins: 0,
        };
        let spec = build_spec(&w3, Preset::Recommended, &igpu).unwrap();
        let val = |k: &str| {
            spec.rules
                .iter()
                .find(|r| r.key == k)
                .map(|r| r.target_raw.as_str())
        };
        assert_eq!(val("Resolution"), Some("\"1280x720\""));
        assert_eq!(val("AAMode"), Some("5"));
        assert_eq!(val("FSRFramegen"), Some("0"));
        assert_eq!(val("AMDAntiLag"), Some("0"));
        assert_eq!(val("HairWorksLevel"), Some("0"));
        assert_eq!(val("GrassDensity"), Some("1200"));
        assert_eq!(val("CascadeShadowQuality"), Some("0"));
        assert_eq!(val("SSAOEnabled"), Some("0"));
        assert_eq!(val("FSR2Quality"), Some("4"));
        let lim = spec.rules.iter().find(|r| r.key == "LimitFPS").unwrap();
        assert_eq!(lim.section, "Engine");
    }

    #[test]
    fn patches_valve_kv_xml_text_and_cyberpunk_json() {
        let vkv = "\"video.cfg\"\n{\n\t\"setting.mat_vsync\"\t\t\"1\"\n\t\"setting.msaa_samples\"\t\t\"4\"\n}\n";
        let vkv2 = patch_valve_kv(vkv, "setting.mat_vsync", "0");
        let vkv3 = patch_valve_kv(&vkv2, "setting.r_low_latency", "1");
        assert_eq!(read_valve_kv(&vkv3, "setting.mat_vsync").as_deref(), Some("0"));
        assert_eq!(read_valve_kv(&vkv3, "setting.r_low_latency").as_deref(), Some("1"));

        let er = "<config>\n  <ShadowQuality>HIGH</ShadowQuality>\n  <RayTracingQuality>HIGH</RayTracingQuality>\n</config>\n";
        let er2 = patch_xml_text_tag(er, "RayTracingQuality", "OFF");
        assert_eq!(read_xml_text_tag(&er2, "RayTracingQuality").as_deref(), Some("OFF"));
        assert_eq!(read_xml_text_tag(&er2, "ShadowQuality").as_deref(), Some("HIGH"));

        let cp = r#"{"data":[{"group_name":"/graphics/basic","options":[{"name":"VSync","value":true},{"name":"CrowdDensity","value":"High"}]}]}"#;
        let cp2 = patch_cyberpunk_json(cp, "VSync", "false");
        let cp3 = patch_cyberpunk_json(&cp2, "CrowdDensity", "Medium");
        assert_eq!(read_cyberpunk_json(&cp3, "VSync").as_deref(), Some("false"));
        assert_eq!(read_cyberpunk_json(&cp3, "CrowdDensity").as_deref(), Some("Medium"));
    }

    #[test]
    fn delta_force_profile_reads_and_patches_user_system_setting_hd() {
        let tmp = std::env::temp_dir().join(format!("vonryx_df_test_{}", std::process::id()));
        let cfg_dir = tmp.join("Game").join("DeltaForce").join("Saved").join("Config").join("WindowsClient");
        fs::create_dir_all(&cfg_dir).unwrap();
        let ini_path = cfg_dir.join("UserSystemSettingHD.ini");
        let sample = "[/Script/GPGlobalDefines.ClientVideoSettingHD]\r\nShadowQuality=5\r\nVolumetricFogQuality=5\r\nGIQuality=5\r\nbWeaponMotionBlur=True\r\nbDepthOfFieldADS=True\r\nRefreshRate=75\r\n\r\n[FirstLaunchSetting]\r\nConfigurated=True\r\n";
        fs::write(&ini_path, sample).unwrap();

        let hw = HwProfile {
            vendor: "AMD".into(),
            gpu_name: "AMD Radeon RX 9070 XT".into(),
            vram_gb: 16.0,
            threads: 16,
            refresh_hz: 200,
        };
        let df = Game {
            id: "steam:2507950".into(),
            name: "Delta Force".into(),
            launcher: "Steam".into(),
            install_dir: tmp.to_string_lossy().to_string(),
            installed: true,
            cover_url: None,
            hero_url: None,
            square_url: None,
            exe_path: None,
            launch_args: Vec::new(),
            custom: false,
            genres: Vec::new(),
            developer: None,
            release_year: None,
            playtime_mins: 0,
        };

        let spec = build_spec(&df, Preset::Recommended, &hw).unwrap();
        assert_eq!(spec.primary_path.as_deref(), Some(ini_path.as_path()));
        let plan = evaluate_spec(&df, &spec, Preset::Recommended, &hw, &[]);
        assert!(plan.supported && plan.config_found);
        assert!(plan.pending_changes >= 6);
        let fog = plan.changes.iter().find(|c| c.key == "VolumetricFogQuality").unwrap();
        assert_eq!(fog.current, "Máximo");
        assert_eq!(fog.target, "Médio");

        let mut patched = sample.to_string();
        for r in &spec.rules {
            patched = patch_ini_key(&patched, r.section, r.key, &r.target_raw);
        }
        assert_eq!(read_ini_key(&patched, "/Script/GPGlobalDefines.ClientVideoSettingHD", "RefreshRate").as_deref(), Some("200"));
        assert_eq!(read_ini_key(&patched, "/Script/GPGlobalDefines.ClientVideoSettingHD", "VSync").as_deref(), Some("False"));
        assert_eq!(read_ini_key(&patched, "/Script/GPGlobalDefines.ClientVideoSettingHD", "VolumetricFogQuality").as_deref(), Some("1"));
        assert_eq!(read_ini_key(&patched, "/Script/GPGlobalDefines.ClientVideoSettingHD", "bWeaponMotionBlur").as_deref(), Some("False"));
        assert_eq!(read_ini_key(&patched, "FirstLaunchSetting", "Configurated").as_deref(), Some("True"));

        // Simula o Delta Force (Unreal Engine SaveConfig) omitindo chaves iguais ao CDO padrão após aplicar Máximo FPS
        let after_game_save = "[/Script/GPGlobalDefines.ClientVideoSettingHD]\r\nReflectionQuality=0\r\nAmbientOcclusionQuality=0\r\nParticleQuality=0\r\nShadingQuality=1\r\nShadowQuality=0\r\nShadowMapResolution=1\r\nPostProcessQuality=0\r\nRefreshRate=200\r\n\r\n[FirstLaunchSetting]\r\nConfigurated=True\r\n";
        fs::write(&ini_path, after_game_save).unwrap();
        let fps_spec = build_spec(&df, Preset::Fps, &hw).unwrap();
        let fps_plan = evaluate_spec(&df, &fps_spec, Preset::Fps, &hw, &[]);
        assert_eq!(
            fps_plan.pending_changes, 0,
            "Perfil Máximo FPS deve continuar 0 pendências mesmo após UE omitir chaves CDO padrão"
        );
        let rec_plan_after = evaluate_spec(&df, &spec, Preset::Recommended, &hw, &[]);
        assert!(
            rec_plan_after.pending_changes >= 10,
            "Trocar de Máximo FPS para Recomendado deve continuar detectando pendências reais"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn pick_best_preset_tailors_recommendation_by_game_and_hardware() {
        let mk = |name: &str, genres: &[&str]| Game {
            id: format!("test:{name}"),
            name: name.into(),
            launcher: "Steam".into(),
            install_dir: String::new(),
            installed: true,
            cover_url: None,
            hero_url: None,
            square_url: None,
            exe_path: None,
            launch_args: Vec::new(),
            custom: false,
            genres: genres.iter().map(|s| (*s).into()).collect(),
            developer: None,
            release_year: None,
            playtime_mins: 0,
        };
        let high_gpu = HwProfile {
            vendor: "AMD".into(),
            gpu_name: "AMD Radeon RX 9070 XT".into(),
            vram_gb: 16.0,
            threads: 16,
            refresh_hz: 200,
        };
        let mid_gpu = HwProfile {
            vendor: "NVIDIA".into(),
            gpu_name: "NVIDIA GeForce RTX 4060".into(),
            vram_gb: 8.0,
            threads: 12,
            refresh_hz: 144,
        };
        let igpu = HwProfile {
            vendor: "Intel".into(),
            gpu_name: "Intel(R) UHD Graphics 770".into(),
            vram_gb: 2.0,
            threads: 12,
            refresh_hz: 75,
        };

        // Competitivo -> Máximo FPS mesmo em GPU high-end
        assert_eq!(pick_best_preset(&mk("Delta Force", &["Tiro"]), &high_gpu, &[]).0, Preset::Fps);
        assert_eq!(pick_best_preset(&mk("Battlefield™ 6", &["Ação"]), &high_gpu, &[]).0, Preset::Fps);

        // Single-player cinematográfico -> Qualidade em GPU high-VRAM, Equilibrado em mid-range, Máximo FPS em iGPU
        assert_eq!(pick_best_preset(&mk("The Witcher 3: Wild Hunt", &["RPG"]), &high_gpu, &[]).0, Preset::Quality);
        assert_eq!(pick_best_preset(&mk("The Legend of Zelda Breath of the Wild", &["Aventura"]), &high_gpu, &[]).0, Preset::Quality);
        assert_eq!(pick_best_preset(&mk("The Witcher 3: Wild Hunt", &["RPG"]), &mid_gpu, &[]).0, Preset::Recommended);
        assert_eq!(pick_best_preset(&mk("The Witcher 3: Wild Hunt", &["RPG"]), &igpu, &[]).0, Preset::Fps);

        // Mundo aberto pesado / looter-shooter -> Equilibrado em GPU dedicada
        assert_eq!(pick_best_preset(&mk("Cyberpunk 2077", &["RPG"]), &high_gpu, &[]).0, Preset::Recommended);
        assert_eq!(pick_best_preset(&mk("Tom Clancy's The Division 2", &["Ação"]), &high_gpu, &[]).0, Preset::Recommended);

        // Resolução "auto" para jogo não otimizado usa o preset recomendado
        let plan_auto = get_plan(&mk("Counter-Strike 2", &["Tiro"]), "auto", &[]);
        assert_eq!(plan_auto.preset, "fps");
        assert_eq!(plan_auto.recommended_preset, "fps");
        assert!(!plan_auto.recommended_reason.is_empty());

        // ColonKv (options.txt do Minecraft)
        let mc_opt = "enableVsync:true\nmaxFps:120\nrenderDistance:32\nrenderClouds:\"true\"\n";
        let mc_opt2 = patch_colon_kv(mc_opt, "enableVsync", "false");
        let mc_opt3 = patch_colon_kv(&mc_opt2, "renderDistance", "16");
        assert_eq!(read_colon_kv(&mc_opt3, "enableVsync").as_deref(), Some("false"));
        assert_eq!(read_colon_kv(&mc_opt3, "renderDistance").as_deref(), Some("16"));
        assert_eq!(read_colon_kv(&mc_opt3, "maxFps").as_deref(), Some("120"));
    }

    #[test]
    fn list_optimized_profiles_matches_saved_backups_and_ids() {
        let profiles = list_optimized_profiles();
        let ids = list_optimized_game_ids();
        assert_eq!(profiles.len(), ids.len());
        for (gid, p) in &profiles {
            assert_eq!(gid, &p.game_id);
            assert!(
                matches!(p.preset.as_str(), "quality" | "recommended" | "fps"),
                "preset normalizado inválido: {}",
                p.preset
            );
        }
        let games = crate::games::detect_all();
        let sessions = store::load_sessions();
        for (gid, p) in &profiles {
            if let Some(g) = games.iter().find(|g| &g.id == gid) {
                let gs: Vec<Session> = sessions.iter().filter(|s| s.game_id == g.id).cloned().collect();
                let plan = get_plan(g, &p.preset, &gs);
                assert!(plan.has_backup);
                assert_eq!(plan.applied_preset.as_deref(), Some(p.preset.as_str()));
                println!(
                    "[SAVED] {} ({}) -> {}/{} ajustes pendentes",
                    g.name,
                    p.preset,
                    plan.pending_changes,
                    plan.changes.len()
                );
            }
        }
    }
}
