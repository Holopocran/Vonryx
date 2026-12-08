//! Detecção de jogos instalados (Steam, Epic, Ubisoft Connect, EA, Battle.net, GOG, Xbox, Minecraft/SKlauncher).

use crate::store;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use winreg::enums::*;
use winreg::RegKey;

fn default_installed() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Game {
    pub id: String,
    pub name: String,
    pub launcher: String,
    pub install_dir: String,
    /// `true` quando o jogo está instalado no PC; `false` quando importado da biblioteca da conta (não instalado).
    #[serde(default = "default_installed")]
    pub installed: bool,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub hero_url: Option<String>,
    /// Tile quadrado 1:1 oficial de console (Xbox BoxArt / PlayStation / Nintendo / SteamGridDB).
    #[serde(default)]
    pub square_url: Option<String>,
    /// Executável específico (usado em jogos adicionados manualmente e emuladores).
    #[serde(default)]
    pub exe_path: Option<String>,
    /// Argumentos opcionais passados ao executável (ex.: caminho da ISO/ROM/EBOOT em emuladores).
    #[serde(default)]
    pub launch_args: Vec<String>,
    #[serde(default)]
    pub custom: bool,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub developer: Option<String>,
    #[serde(default)]
    pub release_year: Option<String>,
    /// Tempo total jogado (minutos) importado das lojas quando disponível.
    #[serde(default)]
    pub playtime_mins: u64,
}

/// Apps da Steam que não são jogos.
pub(crate) const STEAM_IGNORE: &[&str] = &[
    "480", // Spacewar (Steamworks SDK test app)
    "228980", // Steamworks Common Redistributables
    "1070560", "1391110", "1628350", // Steam Linux Runtime
    "1493710", "2180100", "1826330", // Proton
    "250820", // SteamVR
    "431960", // Wallpaper Engine
];

pub fn detect_all() -> Vec<Game> {
    let cfg = store::load_config().library_integrations;
    let mut detected = Vec::new();
    if cfg.steam {
        detected.extend(steam());
    }
    if cfg.epic {
        detected.extend(epic());
    }
    if cfg.ubisoft {
        detected.extend(ubisoft());
    }
    if cfg.gog {
        detected.extend(gog());
    }
    if cfg.rockstar {
        detected.extend(rockstar());
    }
    if cfg.xbox {
        detected.extend(xbox());
    }
    if cfg.minecraft {
        detected.extend(minecraft());
    }
    detected.extend(azoth());
    if cfg.riot {
        detected.extend(crate::library_sync::detect_riot_installed());
    }
    if cfg.amazon {
        detected.extend(crate::library_sync::detect_amazon_games(cfg.import_uninstalled));
    }
    if cfg.itch {
        detected.extend(crate::library_sync::detect_itch_games(cfg.import_uninstalled));
    }
    if cfg.ea || cfg.battlenet {
        for g in uninstall_registry() {
            if crate::library_sync::launcher_enabled(&g.launcher, &cfg) {
                detected.push(g);
            }
        }
    }
    // Remove duplicados pelo diretório de instalação entre launchers instalados
    let mut seen_dirs = std::collections::HashSet::new();
    let mut seen_ids = std::collections::HashSet::new();
    detected.retain(|g| {
        if !seen_ids.insert(g.id.to_lowercase()) {
            return false;
        }
        if g.installed && !g.install_dir.is_empty() {
            seen_dirs.insert(g.install_dir.to_lowercase().trim_end_matches('\\').to_string())
        } else {
            true
        }
    });

    // Mescla jogos adicionados manualmente (sempre mantidos; se o manual já apontar para o NewWorld.exe do Azoth,
    // preserva o ID/sessões do manual e remove o duplicado automático, marcando-o como Azoth Launcher)
    let mut games = detected;
    for mut g in store::load_custom_games() {
        g.custom = true;
        g.installed = true;
        if is_azoth_new_world(&g) {
            if let Some(pos) = games.iter().position(|x| x.id == "azoth:new_world") {
                let auto = games.remove(pos);
                g.launcher = auto.launcher;
                if g.name.eq_ignore_ascii_case("newworld") {
                    g.name = auto.name;
                }
                if g.genres.is_empty() {
                    g.genres = auto.genres;
                }
                if g.developer.is_none() {
                    g.developer = auto.developer;
                }
                if g.release_year.is_none() {
                    g.release_year = auto.release_year;
                }
            }
        }
        if !games.iter().any(|x| x.id == g.id) {
            games.push(g);
        }
    }

    // Detecta jogos de emuladores (PCSX2, RPCS3, shadPS4, Cemu, Switch, etc.) e jogos portáteis/locais
    let emu_games = crate::emulators::detect_all(&cfg, &games);
    games.extend(emu_games);

    // Mescla jogos não instalados das integrações (Steam, Epic, EA, GOG Galaxy, Playnite)
    crate::library_sync::merge_uninstalled_catalog(&mut games, &cfg);

    games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    crate::metadata::apply_cached(&mut games);
    games
}

/// Cria um jogo manual a partir de um arquivo `.exe` ou de uma pasta de instalação.
pub fn build_custom_game(name: &str, raw_path: &str) -> Result<Game, String> {
    let clean = raw_path.trim().trim_matches('"');
    if clean.is_empty() {
        return Err("Informe o executável (.exe) ou a pasta do jogo".into());
    }
    let path = PathBuf::from(clean);
    if !path.exists() {
        return Err("Caminho não encontrado no computador".into());
    }
    let (install_dir, exe_path, inferred_name) = if path.is_file() {
        let dir = path
            .parent()
            .ok_or("Pasta do executável inválida")?
            .to_string_lossy()
            .to_string();
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        (dir, Some(path.to_string_lossy().to_string()), stem)
    } else {
        let dir_name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        (path.to_string_lossy().to_string(), None, dir_name)
    };
    let final_name = if name.trim().is_empty() {
        inferred_name
    } else {
        name.trim().to_string()
    };
    if final_name.is_empty() {
        return Err("Informe o nome do jogo".into());
    }
    let id = format!("custom:{}", chrono::Local::now().timestamp_millis());
    Ok(Game {
        id,
        name: final_name,
        launcher: "Manual".into(),
        install_dir,
        installed: true,
        cover_url: None,
        hero_url: None,
        square_url: None,
        exe_path,
        launch_args: Vec::new(),
        custom: true,
        genres: Vec::new(),
        developer: None,
        release_year: None,
        playtime_mins: 0,
    })
}

/// Extrai pares "chave" "valor" de arquivos VDF/ACF (formato KeyValues da Valve).
fn vdf_values(text: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{}\"", key.to_lowercase());
    text.lines()
        .filter_map(|l| {
            let t = l.trim();
            if t.to_lowercase().starts_with(&needle) {
                let rest = t[needle.len()..].trim();
                let v = rest.trim_matches('"');
                Some(v.replace("\\\\", "\\"))
            } else {
                None
            }
        })
        .collect()
}

fn steam() -> Vec<Game> {
    let mut out = Vec::new();
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Valve\\Steam") else {
        return out;
    };
    let Ok(steam_path) = key.get_value::<String, _>("SteamPath") else {
        return out;
    };
    let steam_path = PathBuf::from(steam_path.replace('/', "\\"));
    let mut libraries = vec![steam_path.clone()];
    if let Ok(t) = fs::read_to_string(steam_path.join("steamapps\\libraryfolders.vdf")) {
        libraries.extend(vdf_values(&t, "path").into_iter().map(PathBuf::from));
    }
    libraries.sort();
    libraries.dedup();

    for lib in libraries {
        let apps = lib.join("steamapps");
        let Ok(entries) = fs::read_dir(&apps) else { continue };
        for e in entries.flatten() {
            let fname = e.file_name().to_string_lossy().to_string();
            if !(fname.starts_with("appmanifest_") && fname.ends_with(".acf")) {
                continue;
            }
            let Ok(t) = fs::read_to_string(e.path()) else { continue };
            let appid = vdf_values(&t, "appid").into_iter().next().unwrap_or_default();
            let name = vdf_values(&t, "name").into_iter().next().unwrap_or_default();
            let dir = vdf_values(&t, "installdir").into_iter().next().unwrap_or_default();
            if appid.is_empty() || name.is_empty() || STEAM_IGNORE.contains(&appid.as_str()) {
                continue;
            }
            let install = apps.join("common").join(&dir);
            if !install.exists() {
                continue;
            }
            out.push(Game {
                id: format!("steam:{appid}"),
                name,
                launcher: "Steam".into(),
                install_dir: install.to_string_lossy().into(),
                installed: true,
                cover_url: Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_600x900.jpg"
                )),
                hero_url: Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_hero.jpg"
                )),
                square_url: None,
                exe_path: None,
                launch_args: Vec::new(),
                custom: false,
                genres: Vec::new(),
                developer: None,
                release_year: None,
                playtime_mins: 0,
            });
        }
    }
    out
}

fn epic() -> Vec<Game> {
    let mut out = Vec::new();
    let dir = Path::new("C:\\ProgramData\\Epic\\EpicGamesLauncher\\Data\\Manifests");
    let Ok(entries) = fs::read_dir(dir) else { return out };
    for e in entries.flatten() {
        if e.path().extension().is_none_or(|x| x != "item") {
            continue;
        }
        let Ok(t) = fs::read_to_string(e.path()) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) else { continue };
        let name = v["DisplayName"].as_str().unwrap_or_default();
        let loc = v["InstallLocation"].as_str().unwrap_or_default();
        let cats = v["AppCategories"].to_string();
        if name.is_empty() || loc.is_empty() || !cats.contains("games") {
            continue;
        }
        out.push(Game {
            id: format!("epic:{}", v["AppName"].as_str().unwrap_or(name)),
            name: name.into(),
            launcher: "Epic Games".into(),
            install_dir: loc.replace('/', "\\"),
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
        });
    }
    out
}

fn ubisoft() -> Vec<Game> {
    let mut out = Vec::new();
    let Ok(installs) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SOFTWARE\\WOW6432Node\\Ubisoft\\Launcher\\Installs")
    else {
        return out;
    };
    for id in installs.enum_keys().flatten() {
        let Ok(k) = installs.open_subkey(&id) else { continue };
        let Ok(dir) = k.get_value::<String, _>("InstallDir") else { continue };
        let dir = dir.replace('/', "\\");
        let name = Path::new(dir.trim_end_matches('\\'))
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("Ubisoft {id}"));
        out.push(Game {
            id: format!("ubisoft:{id}"),
            name,
            launcher: "Ubisoft Connect".into(),
            install_dir: dir,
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
        });
    }
    out
}

fn gog() -> Vec<Game> {
    let mut out = Vec::new();
    let Ok(games) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey("SOFTWARE\\WOW6432Node\\GOG.com\\Games")
    else {
        return out;
    };
    for id in games.enum_keys().flatten() {
        let Ok(k) = games.open_subkey(&id) else { continue };
        let (Ok(name), Ok(path)) = (k.get_value::<String, _>("gameName"), k.get_value::<String, _>("path"))
        else {
            continue;
        };
        out.push(Game {
            id: format!("gog:{id}"),
            name,
            launcher: "GOG".into(),
            install_dir: path,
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
        });
    }
    out
}

fn rockstar() -> Vec<Game> {
    let mut out = Vec::new();
    for root in [
        "SOFTWARE\\WOW6432Node\\Rockstar Games",
        "SOFTWARE\\Rockstar Games",
    ] {
        let Ok(rg) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(root) else { continue };
        for sub in rg.enum_keys().flatten() {
            let low = sub.to_lowercase();
            if low.contains("launcher") || low.contains("social club") || low == "steam" {
                continue;
            }
            let Ok(k) = rg.open_subkey(&sub) else { continue };
            let dir = k
                .get_value::<String, _>("InstallFolder")
                .or_else(|_| k.get_value::<String, _>("InstallFolderSteam"))
                .or_else(|_| k.get_value::<String, _>("InstallFolderEpic"))
                .unwrap_or_default();
            let dir = dir.trim().trim_matches('"').to_string();
            if dir.is_empty() || !Path::new(&dir).exists() {
                continue;
            }
            let name = Path::new(dir.trim_end_matches('\\'))
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .filter(|s| s.len() > 2)
                .unwrap_or_else(|| sub.clone());
            out.push(Game {
                id: format!("rockstar:{sub}"),
                name,
                launcher: "Rockstar".into(),
                install_dir: dir,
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
            });
        }
    }
    out
}

fn xbox() -> Vec<Game> {
    let mut out = Vec::new();
    const IGNORE: &[&str] = &["gamesave", "minecraft launcher", "gamingservices"];
    for letter in b'C'..=b'Z' {
        let base = PathBuf::from(format!("{}:\\XboxGames", letter as char));
        let Ok(entries) = fs::read_dir(&base) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            if !path.is_dir() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if IGNORE.contains(&name.to_lowercase().as_str()) {
                continue;
            }
            // Confirma que tem pasta Content (estrutura padrão de jogos Xbox/MS Store)
            if !path.join("Content").is_dir() {
                continue;
            }
            out.push(Game {
                id: format!("xbox:{}", name.to_lowercase().replace(' ', "_")),
                name,
                launcher: "Xbox".into(),
                install_dir: path.to_string_lossy().into(),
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
            });
        }
    }
    out
}

fn find_sklauncher_dir() -> Option<PathBuf> {
    if let Ok(hkcu_unins) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall")
    {
        for sub in hkcu_unins.enum_keys().flatten() {
            let Ok(k) = hkcu_unins.open_subkey(&sub) else { continue };
            let name = k.get_value::<String, _>("DisplayName").unwrap_or_default();
            if name.to_lowercase().contains("sklauncher") {
                if let Ok(loc) = k.get_value::<String, _>("InstallLocation") {
                    let p = PathBuf::from(loc.trim().trim_matches('"'));
                    if p.is_dir() {
                        return Some(p);
                    }
                }
            }
        }
    }
    let mut cands = Vec::new();
    if let Ok(roaming) = std::env::var("APPDATA") {
        cands.push(PathBuf::from(&roaming).join("SKlauncher"));
        cands.push(PathBuf::from(&roaming).join("sklauncher"));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        cands.push(PathBuf::from(&local).join("Programs").join("SKlauncher"));
        cands.push(PathBuf::from(&local).join("SKlauncher"));
    }
    cands.into_iter().find(|p| {
        p.join("SKlauncher.jar").is_file() || p.join("SKlauncher.exe").is_file()
    })
}

fn find_minecraft_runtime_javaw(mc_dir: &Path) -> Option<PathBuf> {
    let runtime = mc_dir.join("runtime");
    let Ok(rd) = fs::read_dir(&runtime) else { return None };
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in rd.flatten() {
        let comp = entry.file_name();
        let cand = entry
            .path()
            .join("windows-x64")
            .join(&comp)
            .join("bin")
            .join("javaw.exe");
        if cand.is_file() {
            let mtime = fs::metadata(&cand)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            if best.as_ref().is_none_or(|b| mtime > b.0) {
                best = Some((mtime, cand));
            }
        }
    }
    best.map(|(_, p)| p)
}

fn resolve_minecraft_launch(game: &Game) -> Option<LaunchTarget> {
    let mc_dir = Path::new(&game.install_dir);
    // 1. SKlauncher (prioritário quando detectado/instalado)
    if let Some(sk_dir) = find_sklauncher_dir() {
        let sk_exe = sk_dir.join("SKlauncher.exe");
        if sk_exe.is_file() {
            return Some(LaunchTarget::Exe(sk_exe));
        }
        let sk_jar = sk_dir.join("SKlauncher.jar");
        if sk_jar.is_file() {
            let javaw = [
                sk_dir.join("jre").join("bin").join("javaw.exe"),
                find_minecraft_runtime_javaw(mc_dir).unwrap_or_default(),
            ]
            .into_iter()
            .find(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from("javaw.exe"));
            return Some(LaunchTarget::ExeWithArgs(
                javaw,
                vec![
                    "-Xmx512M".into(),
                    "-jar".into(),
                    sk_jar.to_string_lossy().into(),
                ],
            ));
        }
    }
    // 2. Outros launchers Java populares (Prism, Modrinth, TLauncher) e Minecraft Launcher oficial
    let mut exe_cands = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        exe_cands.push(PathBuf::from(&local).join("Programs").join("PrismLauncher").join("prismlauncher.exe"));
        exe_cands.push(PathBuf::from(&local).join("Programs").join("Modrinth App").join("Modrinth App.exe"));
    }
    exe_cands.push(mc_dir.join("TLauncher.exe"));
    exe_cands.push(PathBuf::from(r"C:\XboxGames\Minecraft Launcher\Content\Minecraft.exe"));
    exe_cands.push(PathBuf::from(r"C:\Program Files (x86)\Minecraft Launcher\MinecraftLauncher.exe"));
    exe_cands.into_iter().find(|p| p.is_file()).map(LaunchTarget::Exe)
}

/// Detecta Minecraft Java Edition via SKlauncher, Prism, Modrinth, TLauncher ou Minecraft Launcher oficial.
fn minecraft() -> Vec<Game> {
    let Ok(roaming) = std::env::var("APPDATA") else {
        return Vec::new();
    };
    let mc_dir = PathBuf::from(&roaming).join(".minecraft");
    if !mc_dir.is_dir() {
        return Vec::new();
    }
    let has_mc_data = mc_dir.join("versions").is_dir()
        || mc_dir.join("launcher_profiles.json").is_file()
        || mc_dir.join("options.txt").is_file()
        || mc_dir.join("sklauncher-fx.jar").is_file();
    if !has_mc_data {
        return Vec::new();
    }

    let launcher = if find_sklauncher_dir().is_some()
        || mc_dir.join("sklauncher-fx.jar").is_file()
        || mc_dir.join("sklauncher").is_dir()
    {
        "SKlauncher"
    } else if PathBuf::from(&roaming).join("PrismLauncher").is_dir() {
        "Prism Launcher"
    } else if PathBuf::from(&roaming).join("ModrinthApp").is_dir() {
        "Modrinth"
    } else if mc_dir.join("TLauncher.exe").is_file() || PathBuf::from(&roaming).join(".tlauncher").is_dir() {
        "TLauncher"
    } else {
        "Minecraft"
    };

    vec![Game {
        id: "minecraft:java".into(),
        name: "Minecraft".into(),
        launcher: launcher.into(),
        install_dir: mc_dir.to_string_lossy().into(),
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
    }]
}

/// EA app e Battle.net registram os jogos na lista de programas instalados do Windows.
fn uninstall_registry() -> Vec<Game> {
    let mut out = Vec::new();
    for root in [
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
    ] {
        let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(root) else { continue };
        for sub in key.enum_keys().flatten() {
            let Ok(k) = key.open_subkey(&sub) else { continue };
            let publisher = k.get_value::<String, _>("Publisher").unwrap_or_default();
            let launcher = if publisher.contains("Electronic Arts") {
                "EA app"
            } else if publisher.contains("Blizzard") {
                "Battle.net"
            } else {
                continue;
            };
            let name = k.get_value::<String, _>("DisplayName").unwrap_or_default();
            let dir = k.get_value::<String, _>("InstallLocation").unwrap_or_default();
            let low = name.to_lowercase();
            if name.is_empty()
                || dir.is_empty()
                || low.contains("battle.net")
                || low == "ea app"
                || low.contains("origin")
            {
                continue;
            }
            out.push(Game {
                id: format!("reg:{sub}"),
                name,
                launcher: launcher.into(),
                install_dir: dir.trim_matches('"').to_string(),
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
            });
        }
    }
    out
}

/// Destino resolvido para abrir um jogo pelo VONRYX (URI oficial do launcher ou executável `.exe`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchTarget {
    Url(String),
    Exe(PathBuf),
    ExeWithArgs(PathBuf, Vec<String>),
}

const EXE_SKIP_SUBSTRS: &[&str] = &[
    "unins",
    "setup",
    "redist",
    "vcredist",
    "dxsetup",
    "crash",
    "report",
    "updater",
    "cleanup",
    "benchmark",
    "config",
    "easyanticheat",
    "eac_",
    "battleye",
    "beservice",
    "webview",
    "cefprocess",
    "helper",
    "server",
    "dedicated",
    "editor",
    "modtool",
    "7z",
    "dotnet",
    "physx",
    "directx",
];

fn reg_gog_exe(gog_id: &str) -> Option<PathBuf> {
    let sub = format!("SOFTWARE\\WOW6432Node\\GOG.com\\Games\\{gog_id}");
    let k = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(&sub).ok()?;
    let raw = k.get_value::<String, _>("exe").ok()?;
    let p = PathBuf::from(raw.trim().trim_matches('"'));
    p.is_file().then_some(p)
}

fn reg_uninstall_icon_exe(reg_sub: &str) -> Option<PathBuf> {
    for root in [
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
    ] {
        let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(format!("{root}\\{reg_sub}")) else {
            continue;
        };
        let Ok(icon) = k.get_value::<String, _>("DisplayIcon") else { continue };
        let clean = icon.split(',').next().unwrap_or("").trim().trim_matches('"');
        let low = clean.to_lowercase();
        if low.ends_with(".exe") && !low.contains("unins") && !low.contains("setup") {
            let p = PathBuf::from(clean);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn xbox_config_exe(dir: &Path) -> Option<PathBuf> {
    let cfg = dir.join("MicrosoftGame.config");
    let text = fs::read_to_string(&cfg).ok()?;
    for line in text.lines() {
        let low = line.to_lowercase();
        if !low.contains("<executable") {
            continue;
        }
        if let Some(pos) = low.find("name=\"") {
            let rest = &line[pos + 6..];
            if let Some(end) = rest.find('"') {
                let rel = &rest[..end];
                let cand = dir.join(rel);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    None
}

fn collect_exes(dir: &Path, depth: u8, out: &mut Vec<(PathBuf, u8)>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_file() {
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
                out.push((p, depth));
            }
        } else if p.is_dir() && depth < 2 {
            let dname = e.file_name().to_string_lossy().to_lowercase();
            if matches!(
                dname.as_str(),
                "_commonredist" | "redist" | "directx" | "vcredist" | "support" | "installer" | "__installer" | "crashreport" | "easyanticheat" | "battleye"
            ) {
                continue;
            }
            collect_exes(&p, depth + 1, out);
        }
    }
}

fn find_rockstar_redirector(install_dir: &str) -> Option<PathBuf> {
    let root = Path::new(install_dir);
    let entries = fs::read_dir(root).ok()?;
    for e in entries.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
            continue;
        }
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if stem.starts_with("play") && !EXE_SKIP_SUBSTRS.iter().any(|s| stem.contains(s)) {
            return Some(p);
        }
    }
    None
}

fn rockstar_launcher_exe() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for root in [
        "SOFTWARE\\WOW6432Node\\Rockstar Games\\Launcher",
        "SOFTWARE\\Rockstar Games\\Launcher",
    ] {
        if let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(root) {
            if let Ok(dir) = k.get_value::<String, _>("InstallFolder") {
                let d = dir.trim().trim_matches('"');
                if !d.is_empty() {
                    dirs.push(PathBuf::from(d));
                }
            }
        }
    }
    dirs.push(PathBuf::from(r"C:\Program Files\Rockstar Games\Launcher"));
    dirs.push(PathBuf::from(r"C:\Program Files (x86)\Rockstar Games\Launcher"));

    for d in dirs {
        for exe in ["LauncherPatcher.exe", "Launcher.exe"] {
            let cand = d.join(exe);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn find_best_exe(install_dir: &str, game_name: &str, prefer_launcher: bool) -> Option<PathBuf> {
    let root = Path::new(install_dir);
    if !root.is_dir() {
        return None;
    }
    let mut found = Vec::new();
    collect_exes(root, 0, &mut found);
    if found.is_empty() {
        return None;
    }

    let tokens: Vec<String> = game_name
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| t.len() >= 3)
        .map(String::from)
        .collect();

    let mut best: Option<(i64, PathBuf)> = None;
    for (path, depth) in found {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if EXE_SKIP_SUBSTRS.iter().any(|s| stem.contains(s)) || stem.ends_with("_be") {
            continue;
        }
        if !prefer_launcher && stem.contains("launcher") && !stem.starts_with("play") {
            continue;
        }

        let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let mut score: i64 = (size / (1024 * 1024)).min(150) as i64;
        if depth == 0 {
            score += 35;
        } else if depth == 1 {
            score += 15;
        }
        if prefer_launcher && (stem.contains("launcher") || stem.starts_with("play")) {
            score += 160;
        }
        if stem.starts_with("play") || stem.ends_with("shipping") {
            score += 45;
        }
        let compact_stem: String = stem.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        for tok in &tokens {
            if compact_stem.contains(tok) {
                score += 40;
            }
        }
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, path));
        }
    }
    best.map(|(_, p)| p)
}

/// Resolve o executável real do jogo para aplicar otimizações do Windows (Preferência de GPU,
/// otimizações de apresentação em janela e escala DPI) — evita redirecionadores/launchers.
pub fn find_game_exe_for_boost(game: &Game) -> Option<PathBuf> {
    if let Some(exe) = &game.exe_path {
        let p = PathBuf::from(exe);
        if p.is_file() {
            return Some(p);
        }
    }
    if game.id.starts_with("minecraft:") && !game.install_dir.is_empty() {
        if let Some(javaw) = find_minecraft_runtime_javaw(Path::new(&game.install_dir)) {
            return Some(javaw);
        }
    }
    if game.id.starts_with("xbox:") && !game.install_dir.is_empty() {
        let root = Path::new(&game.install_dir);
        let content = root.join("Content");
        if let Some(exe) = xbox_config_exe(&content).or_else(|| xbox_config_exe(root)) {
            return Some(exe);
        }
    }
    if let Some(gog_id) = game.id.strip_prefix("gog:") {
        if let Some(exe) = reg_gog_exe(gog_id) {
            return Some(exe);
        }
    }
    if !game.install_dir.is_empty() {
        if let Some(exe) = find_best_exe(&game.install_dir, &game.name, false) {
            return Some(exe);
        }
    }
    None
}

/// Localiza o executável do Azoth Launcher (`%LOCALAPPDATA%\Programs\azoth-launcher\Azoth Launcher.exe` ou Registro).
fn azoth_launcher_exe() -> Option<PathBuf> {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(&local).join(r"Programs\azoth-launcher\Azoth Launcher.exe");
        if p.is_file() {
            return Some(p);
        }
        let p2 = PathBuf::from(&local).join(r"Programs\Azoth Launcher\Azoth Launcher.exe");
        if p2.is_file() {
            return Some(p2);
        }
    }
    if let Ok(uninst) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall")
    {
        for sub in uninst.enum_keys().flatten() {
            let Ok(k) = uninst.open_subkey(&sub) else { continue };
            let name: String = k.get_value("DisplayName").unwrap_or_default();
            if !name.to_lowercase().contains("azoth") {
                continue;
            }
            let icon: String = k.get_value("DisplayIcon").unwrap_or_default();
            let clean = icon.split(',').next().unwrap_or("").trim().trim_matches('"');
            if !clean.is_empty() {
                let p = PathBuf::from(clean);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Lê `gameDir` configurado em `%LOCALAPPDATA%\Azoth\Launcher\settings.json`.
fn azoth_game_dir() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let cfg_path = PathBuf::from(local).join(r"Azoth\Launcher\settings.json");
    let raw = fs::read_to_string(cfg_path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let dir = v.get("gameDir").and_then(|x| x.as_str())?.trim();
    if dir.is_empty() {
        return None;
    }
    let p = PathBuf::from(dir);
    p.is_dir().then_some(p)
}

fn is_azoth_new_world(game: &Game) -> bool {
    if game.id.starts_with("azoth:") || game.launcher.eq_ignore_ascii_case("Azoth Launcher") {
        return true;
    }
    let exe_low = game.exe_path.as_deref().unwrap_or("").to_lowercase();
    let dir_low = game.install_dir.to_lowercase();
    let is_nw = exe_low.ends_with("newworld.exe") || dir_low.contains("new world");
    if !is_nw {
        return false;
    }
    if dir_low.contains("\\azoth\\") || exe_low.contains("\\azoth\\") {
        return true;
    }
    if let Some(az_dir) = azoth_game_dir() {
        let az_low = az_dir.to_string_lossy().to_lowercase();
        if !az_low.is_empty() && (dir_low.starts_with(&az_low) || exe_low.starts_with(&az_low)) {
            return true;
        }
    }
    false
}

/// Detecta automaticamente New World instalado pelo Azoth Launcher (`settings.json` -> `gameDir`).
fn azoth() -> Vec<Game> {
    let Some(game_dir) = azoth_game_dir() else {
        return Vec::new();
    };
    let nw_exe = game_dir.join(r"Bin64\NewWorld.exe");
    if !nw_exe.is_file() || azoth_launcher_exe().is_none() {
        return Vec::new();
    }
    vec![Game {
        id: "azoth:new_world".into(),
        name: "New World".into(),
        launcher: "Azoth Launcher".into(),
        install_dir: game_dir.to_string_lossy().into_owned(),
        installed: true,
        cover_url: None,
        hero_url: None,
        square_url: None,
        exe_path: Some(nw_exe.to_string_lossy().into_owned()),
        launch_args: Vec::new(),
        custom: false,
        genres: vec!["MMO".into(), "RPG".into()],
        developer: Some("Amazon Games".into()),
        release_year: Some("2021".into()),
        playtime_mins: 0,
    }]
}

/// Resolve a melhor forma de abrir o jogo (protocolo nativo do launcher ou executável `.exe`).
pub fn resolve_launch_target(game: &Game) -> Result<LaunchTarget, String> {
    if is_azoth_new_world(game) {
        if let Some(launcher) = azoth_launcher_exe() {
            return Ok(LaunchTarget::Exe(launcher));
        }
    }
    if let Some(exe) = &game.exe_path {
        let p = PathBuf::from(exe);
        if p.is_file() {
            return if game.launch_args.is_empty() {
                Ok(LaunchTarget::Exe(p))
            } else {
                Ok(LaunchTarget::ExeWithArgs(p, game.launch_args.clone()))
            };
        }
    }
    if game.id.starts_with("minecraft:") {
        if let Some(target) = resolve_minecraft_launch(game) {
            return Ok(target);
        }
    }
    if let Some(appid) = game.id.strip_prefix("steam:") {
        if !appid.is_empty() {
            return Ok(LaunchTarget::Url(format!("steam://rungameid/{appid}")));
        }
    }
    if let Some(app_name) = game.id.strip_prefix("epic:") {
        if !app_name.is_empty() {
            return Ok(LaunchTarget::Url(format!(
                "com.epicgames.launcher://apps/{app_name}?action=launch&silent=true"
            )));
        }
    }
    if let Some(ubi_id) = game.id.strip_prefix("ubisoft:") {
        if !ubi_id.is_empty() {
            return Ok(LaunchTarget::Url(format!("uplay://launch/{ubi_id}/0")));
        }
    }
    let is_rockstar = game.id.starts_with("rockstar:")
        || game.launcher.eq_ignore_ascii_case("Rockstar")
        || (!game.install_dir.is_empty() && Path::new(&game.install_dir).join("title.rgl").is_file());
    if is_rockstar {
        // Jogos Rockstar (GTA V / Enhanced, RDR2, etc.) exigem abertura pelo Rockstar Games Launcher
        // para não disparar ERR_NO_LAUNCHER: usa o redirecionador oficial Play*.exe (ex.: PlayGTAV.exe)
        // ou invoca LauncherPatcher.exe / Launcher.exe com -launchTitleInFolder.
        if let Some(redirector) = find_rockstar_redirector(&game.install_dir) {
            return Ok(LaunchTarget::Exe(redirector));
        }
        if !game.install_dir.is_empty() {
            if let Some(launcher) = rockstar_launcher_exe() {
                return Ok(LaunchTarget::ExeWithArgs(
                    launcher,
                    vec!["-launchTitleInFolder".into(), game.install_dir.clone()],
                ));
            }
        }
    }
    if let Some(gog_id) = game.id.strip_prefix("gog:") {
        if let Some(exe) = reg_gog_exe(gog_id) {
            return Ok(LaunchTarget::Exe(exe));
        }
        if let Some(exe) = find_best_exe(&game.install_dir, &game.name, false) {
            return Ok(LaunchTarget::Exe(exe));
        }
        if !gog_id.is_empty() {
            return Ok(LaunchTarget::Url(format!("goggalaxy://openGameView/{gog_id}")));
        }
    }
    if game.id.starts_with("xbox:") {
        let root = Path::new(&game.install_dir);
        let content = root.join("Content");
        for cand in [
            content.join("gamelaunchhelper.exe"),
            root.join("gamelaunchhelper.exe"),
        ] {
            if cand.is_file() {
                return Ok(LaunchTarget::Exe(cand));
            }
        }
        if let Some(exe) = xbox_config_exe(&content).or_else(|| xbox_config_exe(root)) {
            return Ok(LaunchTarget::Exe(exe));
        }
    }
    if let Some(reg_sub) = game.id.strip_prefix("reg:") {
        let prefer_launcher = game.launcher == "Battle.net";
        if prefer_launcher {
            if let Some(exe) = find_best_exe(&game.install_dir, &game.name, true) {
                return Ok(LaunchTarget::Exe(exe));
            }
        }
        if let Some(exe) = reg_uninstall_icon_exe(reg_sub) {
            return Ok(LaunchTarget::Exe(exe));
        }
    }
    if let Some(exe) = find_best_exe(&game.install_dir, &game.name, game.launcher == "Rockstar") {
        return Ok(LaunchTarget::Exe(exe));
    }
    if game.id.starts_with("ps4")
        || game.id.starts_with("ps2:")
        || game.id.starts_with("ps3")
        || game.id.starts_with("switch:")
        || game.id.starts_with("cemu:")
        || game.id.starts_with("dolphin:")
        || game.id.starts_with("psp:")
        || game.id.starts_with("xenia:")
    {
        return Err(format!(
            "Emulador de {} não encontrado — adicione a pasta do emulador em Ajustes → Integrações de jogos",
            game.launcher
        ));
    }
    Err(format!("Não foi possível localizar o executável de {}", game.name))
}

/// Resolve o destino para instalar (ou abrir a página da biblioteca na loja) de um jogo não instalado.
pub fn resolve_install_target(game: &Game) -> Result<LaunchTarget, String> {
    if let Some(appid) = game.id.strip_prefix("steam:") {
        if !appid.is_empty() && appid.chars().all(|c| c.is_ascii_digit()) {
            return Ok(LaunchTarget::Url(format!("steam://install/{appid}")));
        }
        return Ok(LaunchTarget::Url("steam://open/games".into()));
    }
    if let Some(app_name) = game.id.strip_prefix("epic:") {
        if !app_name.is_empty() {
            return Ok(LaunchTarget::Url(format!(
                "com.epicgames.launcher://apps/{app_name}?action=install"
            )));
        }
        return Ok(LaunchTarget::Url("com.epicgames.launcher://store/library".into()));
    }
    if let Some(ubi_id) = game.id.strip_prefix("ubisoft:") {
        if !ubi_id.is_empty() && ubi_id.chars().all(|c| c.is_ascii_digit()) {
            return Ok(LaunchTarget::Url(format!("uplay://install/{ubi_id}")));
        }
        return Ok(LaunchTarget::Url("uplay://open/games".into()));
    }
    if let Some(gog_id) = game.id.strip_prefix("gog:") {
        if !gog_id.is_empty() {
            return Ok(LaunchTarget::Url(format!("goggalaxy://openGameView/{gog_id}")));
        }
        return Ok(LaunchTarget::Url("goggalaxy://openGames".into()));
    }
    if game.id.starts_with("ea:") || game.launcher.eq_ignore_ascii_case("EA app") {
        return Ok(LaunchTarget::Url("origin2://library/open".into()));
    }
    if game.id.starts_with("xbox:") || game.launcher.eq_ignore_ascii_case("Xbox") {
        return Ok(LaunchTarget::Url("xbox://".into()));
    }
    if let Some(code) = game.id.strip_prefix("battlenet:") {
        if !code.is_empty() {
            return Ok(LaunchTarget::Url(format!("battlenet://{code}")));
        }
        return Ok(LaunchTarget::Url("battlenet://".into()));
    }
    if game.id.starts_with("amazon:") || game.launcher.eq_ignore_ascii_case("Amazon Games") {
        return Ok(LaunchTarget::Url("amazon-games://".into()));
    }
    if game.id.starts_with("itch:") || game.launcher.eq_ignore_ascii_case("itch.io") {
        return Ok(LaunchTarget::Url("itch://library".into()));
    }
    if game.id.starts_with("rockstar:") || game.launcher.eq_ignore_ascii_case("Rockstar") {
        if let Some(launcher) = rockstar_launcher_exe() {
            return Ok(LaunchTarget::Exe(launcher));
        }
    }
    Err(format!(
        "Abra o launcher {} para instalar {}",
        game.launcher, game.name
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vdf() {
        let t = "\"AppState\"\n{\n\t\"appid\"\t\t\"271590\"\n\t\"name\"\t\t\"Grand Theft Auto V\"\n\t\"installdir\"\t\t\"Grand Theft Auto V\"\n}";
        assert_eq!(vdf_values(t, "appid"), vec!["271590"]);
        assert_eq!(vdf_values(t, "name"), vec!["Grand Theft Auto V"]);
        let lib = "\"0\"\n{\n\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n}";
        assert_eq!(vdf_values(lib, "path"), vec!["D:\\SteamLibrary"]);
    }

    #[test]
    fn detect_runs() {
        let g = detect_all();
        println!("{} jogos: {:#?}", g.len(), g.iter().map(|g| (&g.name, &g.launcher)).collect::<Vec<_>>());
    }

    #[test]
    fn custom_game_accepts_exe_and_folder() {
        let exe = std::env::current_exe().unwrap();
        let g = build_custom_game("Meu Jogo", &exe.to_string_lossy()).unwrap();
        assert!(g.custom);
        assert_eq!(g.name, "Meu Jogo");
        assert_eq!(g.launcher, "Manual");
        assert!(g.exe_path.is_some());

        let dir = exe.parent().unwrap();
        let g2 = build_custom_game("", &dir.to_string_lossy()).unwrap();
        assert!(g2.exe_path.is_none());
        assert!(!g2.name.is_empty());

        assert!(build_custom_game("X", "C:\\caminho_que_nao_existe_vonryx").is_err());
    }

    #[test]
    fn resolves_launch_targets_for_launchers_and_custom() {
        let steam = Game {
            id: "steam:292030".into(),
            name: "The Witcher 3".into(),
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
        assert_eq!(
            resolve_launch_target(&steam).unwrap(),
            LaunchTarget::Url("steam://rungameid/292030".into())
        );
        assert_eq!(
            resolve_install_target(&steam).unwrap(),
            LaunchTarget::Url("steam://install/292030".into())
        );

        let epic = Game { id: "epic:Fortnite".into(), launcher: "Epic Games".into(), ..steam.clone() };
        assert_eq!(
            resolve_launch_target(&epic).unwrap(),
            LaunchTarget::Url("com.epicgames.launcher://apps/Fortnite?action=launch&silent=true".into())
        );

        let ubi = Game { id: "ubisoft:5266".into(), launcher: "Ubisoft Connect".into(), ..steam.clone() };
        assert_eq!(
            resolve_launch_target(&ubi).unwrap(),
            LaunchTarget::Url("uplay://launch/5266/0".into())
        );

        let exe = std::env::current_exe().unwrap();
        let manual = Game {
            id: "custom:1".into(),
            launcher: "Manual".into(),
            exe_path: Some(exe.to_string_lossy().into()),
            launch_args: Vec::new(),
            custom: true,
            ..steam.clone()
        };
        assert_eq!(resolve_launch_target(&manual).unwrap(), LaunchTarget::Exe(exe));

        // Rockstar (GTA V Enhanced): deve priorizar PlayGTAV.exe em vez de GTA5_Enhanced.exe (evita ERR_NO_LAUNCHER)
        let tmp = std::env::temp_dir().join(format!("vonryx_rgl_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        let big_exe = tmp.join("GTA5_Enhanced.exe");
        let play_exe = tmp.join("PlayGTAV.exe");
        fs::write(&big_exe, vec![0u8; 2 * 1024 * 1024]).unwrap();
        fs::write(&play_exe, b"stub").unwrap();
        let gtav = Game {
            id: "rockstar:GTAV Enhanced".into(),
            name: "Grand Theft Auto V Enhanced".into(),
            launcher: "Rockstar".into(),
            install_dir: tmp.to_string_lossy().to_string(),
            ..steam
        };
        assert_eq!(resolve_launch_target(&gtav).unwrap(), LaunchTarget::Exe(play_exe));
        let _ = fs::remove_dir_all(&tmp);

        // Azoth New World: reconhece tanto ID nativo quanto cadastro manual apontando para C:\Azoth\...\Bin64\NewWorld.exe
        let az_manual = Game {
            id: "custom:azoth".into(),
            name: "NewWorld".into(),
            launcher: "Manual".into(),
            install_dir: r"C:\Azoth\New World 1.400\Bin64".into(),
            exe_path: Some(r"C:\Azoth\New World 1.400\Bin64\NewWorld.exe".into()),
            custom: true,
            ..gtav
        };
        assert!(is_azoth_new_world(&az_manual));
        if let Some(expected_launcher) = azoth_launcher_exe() {
            assert_eq!(resolve_launch_target(&az_manual).unwrap(), LaunchTarget::Exe(expected_launcher));
        }
    }
}
