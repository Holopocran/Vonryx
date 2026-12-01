//! Detecção de jogos instalados (Steam, Epic, Ubisoft Connect, EA, Battle.net, GOG).

use crate::store;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use winreg::enums::*;
use winreg::RegKey;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Game {
    pub id: String,
    pub name: String,
    pub launcher: String,
    pub install_dir: String,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub hero_url: Option<String>,
    /// Executável específico (usado em jogos adicionados manualmente).
    #[serde(default)]
    pub exe_path: Option<String>,
    #[serde(default)]
    pub custom: bool,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub developer: Option<String>,
    #[serde(default)]
    pub release_year: Option<String>,
}

/// Apps da Steam que não são jogos.
const STEAM_IGNORE: &[&str] = &[
    "480", // Spacewar (Steamworks SDK test app)
    "228980", // Steamworks Common Redistributables
    "1070560", "1391110", "1628350", // Steam Linux Runtime
    "1493710", "2180100", "1826330", // Proton
    "250820", // SteamVR
    "431960", // Wallpaper Engine
];

pub fn detect_all() -> Vec<Game> {
    let mut detected = Vec::new();
    detected.extend(steam());
    detected.extend(epic());
    detected.extend(ubisoft());
    detected.extend(gog());
    detected.extend(rockstar());
    detected.extend(xbox());
    detected.extend(uninstall_registry());
    // Remove duplicados pelo diretório de instalação entre launchers detectados
    let mut seen = std::collections::HashSet::new();
    detected.retain(|g| seen.insert(g.install_dir.to_lowercase().trim_end_matches('\\').to_string()));

    // Mescla jogos adicionados manualmente (sempre mantidos)
    let mut games = detected;
    for mut g in store::load_custom_games() {
        g.custom = true;
        if !games.iter().any(|x| x.id == g.id) {
            games.push(g);
        }
    }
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
        cover_url: None,
        hero_url: None,
        exe_path,
        custom: true,
        genres: Vec::new(),
        developer: None,
        release_year: None,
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
                cover_url: Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_600x900.jpg"
                )),
                hero_url: None,
                exe_path: None,
                custom: false,
                genres: Vec::new(),
                developer: None,
                release_year: None,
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
            cover_url: None,
            hero_url: None,
            exe_path: None,
            custom: false,
            genres: Vec::new(),
            developer: None,
            release_year: None,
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
            cover_url: None,
            hero_url: None,
            exe_path: None,
            custom: false,
            genres: Vec::new(),
            developer: None,
            release_year: None,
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
            cover_url: None,
            hero_url: None,
            exe_path: None,
            custom: false,
            genres: Vec::new(),
            developer: None,
            release_year: None,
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
                cover_url: None,
                hero_url: None,
                exe_path: None,
                custom: false,
                genres: Vec::new(),
                developer: None,
                release_year: None,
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
                cover_url: None,
                hero_url: None,
                exe_path: None,
                custom: false,
                genres: Vec::new(),
                developer: None,
                release_year: None,
            });
        }
    }
    out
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
                cover_url: None,
                hero_url: None,
                exe_path: None,
                custom: false,
                genres: Vec::new(),
                developer: None,
                release_year: None,
            });
        }
    }
    out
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
}
