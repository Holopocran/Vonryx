//! Armazenamento local (JSON em %LOCALAPPDATA%\VONRYX).

use crate::diagnostics::Diagnosis;
use crate::games::Game;
use crate::metadata::MetadataCache;
use crate::metrics::Metrics;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

fn default_true() -> bool {
    true
}
fn default_overlay_style() -> String {
    "02".to_string()
}
fn default_overlay_position() -> String {
    "top-left".to_string()
}
fn default_overlay_opacity() -> u8 {
    92
}
fn default_overlay_scale() -> u8 {
    100
}
pub fn default_theme() -> String {
    "purple-orange".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlayConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// "01" | "02" | "03" | "04" | "05" | "06"
    #[serde(default = "default_overlay_style")]
    pub style: String,
    /// "top-left" | "top-right" | "bottom-left" | "bottom-right"
    #[serde(default = "default_overlay_position")]
    pub position: String,
    /// 45..=100
    #[serde(default = "default_overlay_opacity")]
    pub opacity: u8,
    /// 80..=130 (%) — escala visual estilo RTSS
    #[serde(default = "default_overlay_scale")]
    pub scale: u8,
    #[serde(default = "default_true")]
    pub show_gpu_details: bool,
    #[serde(default = "default_true")]
    pub show_cpu_details: bool,
    #[serde(default = "default_true")]
    pub show_ram: bool,
    #[serde(default = "default_true")]
    pub show_frametime_graph: bool,
    #[serde(default = "default_true")]
    pub show_api: bool,
    /// Espelhar métricas no slot "VONRYX" do RTSS (para Tela Cheia Exclusiva)
    #[serde(default)]
    pub rtss_bridge: bool,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            style: default_overlay_style(),
            position: default_overlay_position(),
            opacity: default_overlay_opacity(),
            scale: default_overlay_scale(),
            show_gpu_details: true,
            show_cpu_details: true,
            show_ram: true,
            show_frametime_graph: true,
            show_api: true,
            rtss_bridge: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub game_id: String,
    pub game_name: String,
    pub exe: String,
    pub started_at: String,
    pub ended_at: String,
    /// Rótulo livre (ex.: "Antes", "Depois do XMP")
    pub label: String,
    pub metrics: Metrics,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataSourcesConfig {
    #[serde(default = "default_true")]
    pub steam: bool,
    #[serde(default = "default_true")]
    pub xbox: bool,
    #[serde(default = "default_true")]
    pub gog: bool,
    #[serde(default = "default_true")]
    pub launchbox: bool,
    #[serde(default = "default_true")]
    pub cheapshark: bool,
    #[serde(default)]
    pub steamgriddb_key: String,
    #[serde(default)]
    pub rawg_key: String,
}

impl Default for MetadataSourcesConfig {
    fn default() -> Self {
        Self {
            steam: true,
            xbox: true,
            gog: true,
            launchbox: true,
            cheapshark: true,
            steamgriddb_key: String::new(),
            rawg_key: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryIntegrationsConfig {
    /// Importar também jogos não instalados das integrações ativas
    #[serde(default = "default_true")]
    pub import_uninstalled: bool,
    #[serde(default = "default_true")]
    pub steam: bool,
    #[serde(default = "default_true")]
    pub epic: bool,
    #[serde(default = "default_true")]
    pub gog: bool,
    #[serde(default = "default_true")]
    pub ea: bool,
    #[serde(default = "default_true")]
    pub ubisoft: bool,
    #[serde(default = "default_true")]
    pub xbox: bool,
    #[serde(default = "default_true")]
    pub battlenet: bool,
    #[serde(default = "default_true")]
    pub riot: bool,
    #[serde(default = "default_true")]
    pub amazon: bool,
    #[serde(default = "default_true")]
    pub itch: bool,
    #[serde(default = "default_true")]
    pub rockstar: bool,
    #[serde(default = "default_true")]
    pub minecraft: bool,
    /// Detectar automaticamente emuladores (PCSX2, RPCS3, shadPS4, Cemu, Switch, etc.) e jogos portáteis/locais
    #[serde(default = "default_true")]
    pub emulators: bool,
    /// Pastas extras configuradas pelo usuário para buscar jogos e emuladores
    #[serde(default)]
    pub custom_scan_dirs: Vec<String>,
    /// Sincronizar biblioteca local do GOG Galaxy (inclui outras lojas PC conectadas nele)
    #[serde(default = "default_true")]
    pub sync_gog_galaxy: bool,
    /// Sincronizar biblioteca local do Playnite (se instalado no PC)
    #[serde(default = "default_true")]
    pub sync_playnite: bool,
    /// SteamID64 opcional (detectado automaticamente via loginusers.vdf quando vazio)
    #[serde(default)]
    pub steam_id: String,
    /// Chave Steam Web API opcional (permite listar biblioteca Steam completa mesmo com perfil privado)
    #[serde(default)]
    pub steam_api_key: String,
}

impl Default for LibraryIntegrationsConfig {
    fn default() -> Self {
        Self {
            import_uninstalled: true,
            steam: true,
            epic: true,
            gog: true,
            ea: true,
            ubisoft: true,
            xbox: true,
            battlenet: true,
            riot: true,
            amazon: true,
            itch: true,
            rockstar: true,
            minecraft: true,
            emulators: true,
            custom_scan_dirs: Vec::new(),
            sync_gog_galaxy: true,
            sync_playnite: true,
            steam_id: String::new(),
            steam_api_key: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub auto_monitor: bool,
    pub user_name: String,
    #[serde(default = "default_true")]
    pub animations: bool,
    /// Identidade oficial fixa: "purple-orange"
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub overlay: OverlayConfig,
    #[serde(default)]
    pub metadata_sources: MetadataSourcesConfig,
    #[serde(default)]
    pub library_integrations: LibraryIntegrationsConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            auto_monitor: true,
            user_name: String::new(),
            animations: true,
            theme: default_theme(),
            overlay: OverlayConfig::default(),
            metadata_sources: MetadataSourcesConfig::default(),
            library_integrations: LibraryIntegrationsConfig::default(),
        }
    }
}

pub fn root() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
    let p = base.join("VONRYX");
    let _ = fs::create_dir_all(&p);
    p
}

pub fn dir(name: &str) -> PathBuf {
    let p = root().join(name);
    let _ = fs::create_dir_all(&p);
    p
}

fn read_json<T: DeserializeOwned>(path: PathBuf) -> Option<T> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

fn write_json<T: Serialize>(path: PathBuf, v: &T) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_string_pretty(v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    fs::rename(tmp, path).map_err(|e| e.to_string())
}

pub fn load_config() -> Config {
    let mut cfg: Config = read_json(root().join("config.json")).unwrap_or_default();
    cfg.theme = default_theme();
    cfg
}
pub fn save_config(c: &Config) -> Result<(), String> {
    let mut clean = c.clone();
    clean.theme = default_theme();
    write_json(root().join("config.json"), &clean)
}

pub fn load_diagnosis() -> Option<Diagnosis> {
    read_json(root().join("diagnosis.json"))
}
pub fn save_diagnosis(d: &Diagnosis) -> Result<(), String> {
    write_json(root().join("diagnosis.json"), d)
}

pub fn save_session(s: &Session) -> Result<(), String> {
    write_json(dir("sessions").join(format!("{}.json", s.id)), s)
}

pub fn load_sessions() -> Vec<Session> {
    let mut v: Vec<Session> = fs::read_dir(dir("sessions"))
        .map(|rd| rd.flatten().filter_map(|e| read_json(e.path())).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| b.started_at.cmp(&a.started_at));
    v
}

pub fn delete_session(id: &str) -> Result<(), String> {
    if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("id inválido".into());
    }
    fs::remove_file(dir("sessions").join(format!("{id}.json"))).map_err(|e| e.to_string())
}

pub fn set_session_label(id: &str, label: &str) -> Result<(), String> {
    let mut s = load_sessions().into_iter().find(|s| s.id == id).ok_or("sessão não encontrada")?;
    s.label = label.chars().take(40).collect();
    save_session(&s)
}

pub fn load_custom_games() -> Vec<Game> {
    read_json(root().join("custom_games.json")).unwrap_or_default()
}

pub fn add_custom_game(game: Game) -> Result<(), String> {
    let mut list = load_custom_games();
    list.push(game);
    write_json(root().join("custom_games.json"), &list)
}

pub fn remove_custom_game(id: &str) -> Result<(), String> {
    let mut list = load_custom_games();
    list.retain(|g| g.id != id);
    write_json(root().join("custom_games.json"), &list)
}

pub fn load_metadata_cache() -> MetadataCache {
    read_json(root().join("metadata_cache.json")).unwrap_or_default()
}

pub fn save_metadata_cache(cache: &MetadataCache) -> Result<(), String> {
    write_json(root().join("metadata_cache.json"), cache)
}

pub fn load_tweaks_backup() -> crate::tweaks::BackupStore {
    read_json(root().join("tweaks_backup.json")).unwrap_or_default()
}

pub fn save_tweaks_backup(backups: &crate::tweaks::BackupStore) -> Result<(), String> {
    write_json(root().join("tweaks_backup.json"), backups)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_to_official_purple_orange_theme() {
        let def = Config::default();
        assert_eq!(def.theme, "purple-orange");

        let legacy: Config = serde_json::from_str(r#"{"auto_monitor":true,"user_name":"Tester"}"#).unwrap();
        assert_eq!(legacy.theme, "purple-orange");
        assert!(legacy.animations);
        assert!(legacy.library_integrations.import_uninstalled);
        assert!(legacy.library_integrations.steam);
        assert!(legacy.library_integrations.sync_gog_galaxy);
        assert!(legacy.library_integrations.sync_playnite);

        let old_theme: Config =
            serde_json::from_str(r#"{"auto_monitor":true,"user_name":"Tester","theme":"crimson-cyan"}"#).unwrap();
        assert_eq!(old_theme.theme, "crimson-cyan");
    }
}
