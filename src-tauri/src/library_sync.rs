//! Integrações de bibliotecas de jogos PC (instalados e não instalados), inspiradas no Playnite:
//! - Steam: `appinfo.vdf` (Binary VDF v39/v40/v41) + `localconfig.vdf` + `librarycache` + Steam Web API / XML público (com cache local)
//! - Epic Games: `Catalog\catcache.bin` (Base64 JSON com capas, banners e estúdio)
//! - GOG Galaxy: `galaxy-2.0.db` via `winsqlite3.dll` somente leitura (GOG + lojas PC sincronizadas)
//! - Playnite: `library\games.db`, `genres.db`, `companies.db` via leitor LiteDB v4 BSON somente leitura
//! - EA App: `ProgramData\EA Desktop\InstallData`
//! - Riot Games: `ProgramData\Riot Games\Metadata` & `RiotClientInstalls.json`
//! - Amazon Games: `GameInstallInfo.sqlite` & `ProductDetails.sqlite`
//! - itch.io: `butler.db`

use crate::games::{Game, STEAM_IGNORE};
use crate::metadata::{epoch_to_year, https_get, translate_genre};
use crate::sqlite_ro::ReadOnlyDb;
use crate::store::{self, LibraryIntegrationsConfig};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use winreg::enums::*;
use winreg::RegKey;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedLibrarySources {
    pub playnite_installed: bool,
    pub gog_galaxy_installed: bool,
    pub steam_id: Option<String>,
}

/// Detecta localmente quais bancos auxiliares existem neste computador (sem custo nem rede).
pub fn detect_library_sources() -> DetectedLibrarySources {
    let playnite_installed = std::env::var("APPDATA")
        .map(|r| PathBuf::from(r).join(r"Playnite\library\games.db").is_file())
        .unwrap_or(false);
    let gog_galaxy_installed = Path::new(r"C:\ProgramData\GOG.com\Galaxy\storage\galaxy-2.0.db").is_file();
    DetectedLibrarySources {
        playnite_installed,
        gog_galaxy_installed,
        steam_id: detect_steam_id64(),
    }
}

/// Verifica se uma loja/launcher está habilitada na configuração de integrações do usuário.
pub fn launcher_enabled(launcher: &str, cfg: &LibraryIntegrationsConfig) -> bool {
    match launcher.to_lowercase().as_str() {
        "steam" => cfg.steam,
        "epic games" => cfg.epic,
        "gog" => cfg.gog,
        "ea app" => cfg.ea,
        "ubisoft connect" => cfg.ubisoft,
        "xbox" => cfg.xbox,
        "battle.net" => cfg.battlenet,
        "riot games" => cfg.riot,
        "amazon games" => cfg.amazon,
        "itch.io" => cfg.itch,
        "rockstar" => cfg.rockstar,
        "sklauncher" | "prism launcher" | "modrinth" | "tlauncher" | "minecraft" => cfg.minecraft,
        "portátil" | "ps2 (pcsx2)" | "ps3 (rpcs3)" | "ps4 (shadps4)" | "wii u (cemu)"
        | "gc/wii (dolphin)" | "psp (ppsspp)" | "ps1 (duckstation)" | "xbox 360 (xenia)" => {
            cfg.emulators
        }
        s if s.starts_with("switch (") => cfg.emulators,
        "manual" | "bethesda" | "humble" => true,
        _ => true,
    }
}

fn is_non_game_title(title: &str) -> bool {
    let low = title.to_lowercase();
    const SKIP: &[&str] = &[
        "soundtrack",
        "artbook",
        "art book",
        "dedicated server",
        "mod kit",
        "modkit",
        "modding tools",
        "sdk",
        "creation kit",
        "public test",
        "test server",
        "benchmark",
        "redistributable",
        "proton ",
        "steam linux runtime",
        "wallpaper engine",
        "unreal engine",
        "digital extras",
        "bonus content",
        "season pass",
        "dlc",
        "expansion pass",
        "starter pack",
        "upgrade pack",
    ];
    SKIP.iter().any(|s| low.contains(s))
}

fn dedup_genres(raw: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for g in raw {
        if let Some(tr) = translate_genre(&g) {
            if seen.insert(tr.to_lowercase()) {
                out.push(tr);
                if out.len() >= 4 {
                    break;
                }
            }
        }
    }
    out
}

// =========================================================================
// 1. INSTALLED EXTRA LAUNCHERS (Riot Games, Amazon Games, itch.io)
// =========================================================================

pub fn detect_riot_installed() -> Vec<Game> {
    let mut out = Vec::new();
    let meta_root = Path::new(r"C:\ProgramData\Riot Games\Metadata");
    let Ok(entries) = fs::read_dir(meta_root) else {
        return out;
    };
    for e in entries.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let Ok(files) = fs::read_dir(&dir) else { continue };
        for f in files.flatten() {
            let p = f.path();
            let fname = f.file_name().to_string_lossy().to_lowercase();
            if !fname.ends_with(".product_settings.yaml") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&p) else { continue };
            let install_path = text
                .lines()
                .find_map(|l| {
                    let t = l.trim();
                    t.strip_prefix("product_install_full_path:")
                        .map(|v| v.trim().trim_matches('"').replace('/', "\\"))
                })
                .unwrap_or_default();
            if install_path.is_empty() || !Path::new(&install_path).exists() {
                continue;
            }
            let slug = dir
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let slug_low = slug.to_lowercase();
            if slug_low.contains("riotclient") || slug_low.contains("vanguard") {
                continue;
            }
            let (id_key, name) = if slug_low.starts_with("valorant") {
                ("valorant", "VALORANT")
            } else if slug_low.starts_with("league_of_legends") {
                ("league_of_legends", "League of Legends")
            } else if slug_low.starts_with("bacon") {
                ("lor", "Legends of Runeterra")
            } else if slug_low.starts_with("lion") || slug_low.contains("2xko") {
                ("2xko", "2XKO")
            } else {
                continue;
            };
            out.push(Game {
                id: format!("riot:{id_key}"),
                name: name.into(),
                launcher: "Riot Games".into(),
                install_dir: install_path,
                installed: true,
                cover_url: None,
                hero_url: None,
            square_url: None,
                exe_path: None,
                launch_args: Vec::new(),
                custom: false,
                genres: Vec::new(),
                developer: Some("Riot Games".into()),
                release_year: None,
                playtime_mins: 0,
            });
        }
    }
    out
}

pub fn detect_amazon_games(include_uninstalled: bool) -> Vec<Game> {
    let mut out = Vec::new();
    let Ok(local) = std::env::var("LOCALAPPDATA") else {
        return out;
    };
    let sql_dir = PathBuf::from(local).join(r"Amazon Games\Data\Games\Sql");
    let install_db_path = sql_dir.join("GameInstallInfo.sqlite");
    let Some(db) = ReadOnlyDb::open(&install_db_path) else {
        return out;
    };

    // Opcionalmente lê capas/metadados de ProductDetails.sqlite se existir
    let mut details: HashMap<String, (Option<String>, Option<String>, Option<String>)> = HashMap::new();
    if let Some(pdb) = ReadOnlyDb::open(&sql_dir.join("ProductDetails.sqlite")) {
        for row in pdb.query_rows("SELECT Id, ProductTitle, ProductIconUrl, ProductPublisher FROM ProductDetails") {
            let id = row.first().and_then(|v| v.clone()).unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            let title = row.get(1).and_then(|v| v.clone()).filter(|s| !s.is_empty());
            let icon = row.get(2).and_then(|v| v.clone()).filter(|s| s.starts_with("http"));
            let pub_ = row.get(3).and_then(|v| v.clone()).filter(|s| !s.is_empty());
            details.insert(id, (title, icon, pub_));
        }
    }

    for row in db.query_rows("SELECT Id, ProductTitle, InstallDirectory, Installed FROM DbSet") {
        let id = row.first().and_then(|v| v.clone()).unwrap_or_default();
        let title = row
            .get(1)
            .and_then(|v| v.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| details.get(&id).and_then(|d| d.0.clone()))
            .unwrap_or_default();
        let dir = row.get(2).and_then(|v| v.clone()).unwrap_or_default();
        let installed_flag = row.get(3).and_then(|v| v.as_deref()).unwrap_or("0") == "1";
        let installed = installed_flag && !dir.is_empty() && Path::new(&dir).exists();
        if id.is_empty() || title.is_empty() || (!installed && !include_uninstalled) {
            continue;
        }
        let meta = details.get(&id);
        out.push(Game {
            id: format!("amazon:{id}"),
            name: title,
            launcher: "Amazon Games".into(),
            install_dir: if installed { dir } else { String::new() },
            installed,
            cover_url: meta.and_then(|m| m.1.clone()),
            hero_url: None,
            square_url: None,
            exe_path: None,
            launch_args: Vec::new(),
            custom: false,
            genres: Vec::new(),
            developer: meta.and_then(|m| m.2.clone()),
            release_year: None,
            playtime_mins: 0,
        });
    }
    out
}

pub fn detect_itch_games(include_uninstalled: bool) -> Vec<Game> {
    let mut out = Vec::new();
    let Ok(roaming) = std::env::var("APPDATA") else {
        return out;
    };
    let db_path = PathBuf::from(roaming).join(r"itch\db\butler.db");
    let Some(db) = ReadOnlyDb::open(&db_path) else {
        return out;
    };

    let sql = "SELECT g.id, g.title, g.cover_url, g.still_cover_url, c.install_folder_name, il.path \
               FROM games g \
               LEFT JOIN caves c ON c.game_id = g.id \
               LEFT JOIN install_locations il ON il.id = c.install_location_id \
               WHERE g.classification = 'game' OR g.classification IS NULL";
    for row in db.query_rows(sql) {
        let id = row.first().and_then(|v| v.clone()).unwrap_or_default();
        let title = row.get(1).and_then(|v| v.clone()).unwrap_or_default();
        if id.is_empty() || title.is_empty() {
            continue;
        }
        let cover = row
            .get(2)
            .and_then(|v| v.clone())
            .filter(|s| s.starts_with("http"))
            .or_else(|| row.get(3).and_then(|v| v.clone()).filter(|s| s.starts_with("http")));
        let folder = row.get(4).and_then(|v| v.clone()).unwrap_or_default();
        let base = row.get(5).and_then(|v| v.clone()).unwrap_or_default();
        let full_dir = if !base.is_empty() && !folder.is_empty() {
            PathBuf::from(&base).join(&folder)
        } else {
            PathBuf::new()
        };
        let installed = !full_dir.as_os_str().is_empty() && full_dir.is_dir();
        if !installed && !include_uninstalled {
            continue;
        }
        out.push(Game {
            id: format!("itch:{id}"),
            name: title,
            launcher: "itch.io".into(),
            install_dir: if installed {
                full_dir.to_string_lossy().into()
            } else {
                String::new()
            },
            installed,
            cover_url: cover,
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

// =========================================================================
// 2. EPIC GAMES UNINSTALLED (`Catalog\catcache.bin`)
// =========================================================================

fn decode_base64(input: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = [0u8; 4];
    let mut len = 0usize;
    let mut pad = 0usize;
    for &b in input {
        if b.is_ascii_whitespace() {
            continue;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pad += 1;
                0
            }
            _ => return None,
        };
        buf[len] = val;
        len += 1;
        if len == 4 {
            out.push((buf[0] << 2) | (buf[1] >> 4));
            if pad < 2 {
                out.push((buf[1] << 4) | (buf[2] >> 2));
            }
            if pad < 1 {
                out.push((buf[2] << 6) | buf[3]);
            }
            len = 0;
            pad = 0;
        }
    }
    Some(out)
}

pub fn parse_epic_catcache_json(json_str: &str) -> Vec<Game> {
    let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(json_str) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for item in arr {
        // Ignora DLCs / add-ons vinculados a um jogo principal (jogos principais têm mainGameItem.id vazio)
        if item["mainGameItem"]["id"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
        {
            continue;
        }
        let cats: Vec<&str> = item["categories"]
            .as_array()
            .map(|a| a.iter().filter_map(|c| c["path"].as_str()).collect())
            .unwrap_or_default();
        let has_games = cats.iter().any(|p| *p == "games" || p.starts_with("games/"));
        let is_non_game_cat = cats.iter().any(|p| {
            matches!(*p, "engines" | "plugins" | "addons" | "digitalextras" | "software" | "mods")
                || p.starts_with("addons/")
                || p.starts_with("engines/")
        });
        if !has_games || is_non_game_cat {
            continue;
        }
        let title = item["title"].as_str().unwrap_or("").trim();
        if title.is_empty() || is_non_game_title(title) {
            continue;
        }
        let app_id = item["releaseInfo"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|r| r["appId"].as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| item["id"].as_str())
            .unwrap_or("");
        if app_id.is_empty() || !seen.insert(app_id.to_lowercase()) {
            continue;
        }

        let mut cover = None;
        let mut hero = None;
        if let Some(imgs) = item["keyImages"].as_array() {
            for img in imgs {
                let kind = img["type"].as_str().unwrap_or("");
                let url = img["url"].as_str().unwrap_or("");
                if !url.starts_with("http") {
                    continue;
                }
                match kind {
                    "DieselGameBoxTall" => cover = Some(url.to_string()),
                    "OfferImageTall" | "Thumbnail" if cover.is_none() => cover = Some(url.to_string()),
                    "DieselGameBox" => hero = Some(url.to_string()),
                    "OfferImageWide" if hero.is_none() => hero = Some(url.to_string()),
                    _ => {}
                }
            }
        }
        let dev = item["developer"]
            .as_str()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        out.push(Game {
            id: format!("epic:{app_id}"),
            name: title.to_string(),
            launcher: "Epic Games".into(),
            install_dir: String::new(),
            installed: false,
            cover_url: cover,
            hero_url: hero,
            square_url: None,
            exe_path: None,
            launch_args: Vec::new(),
            custom: false,
            genres: Vec::new(),
            developer: dev,
            release_year: None,
            playtime_mins: 0,
        });
    }
    out
}

pub fn epic_uninstalled() -> Vec<Game> {
    let path = Path::new(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Catalog\catcache.bin");
    let Ok(raw) = fs::read(path) else {
        return Vec::new();
    };
    let Some(decoded) = decode_base64(&raw) else {
        return Vec::new();
    };
    let Ok(json_str) = String::from_utf8(decoded) else {
        return Vec::new();
    };
    parse_epic_catcache_json(&json_str)
}

// =========================================================================
// 3. STEAM UNINSTALLED (`appinfo.vdf` Binary VDF + `localconfig.vdf` + `librarycache` + online cache)
// =========================================================================

fn steam_root() -> Option<PathBuf> {
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Valve\\Steam").ok()?;
    let path: String = key.get_value("SteamPath").ok()?;
    let pb = PathBuf::from(path.replace('/', "\\"));
    pb.is_dir().then_some(pb)
}

/// Detecta automaticamente o SteamID64 mais recente em `Steam\config\loginusers.vdf`.
pub fn detect_steam_id64() -> Option<String> {
    let root = steam_root()?;
    let text = fs::read_to_string(root.join(r"config\loginusers.vdf")).ok()?;
    let mut cur_id: Option<String> = None;
    let mut fallback: Option<String> = None;
    for line in text.lines() {
        let t = line.trim();
        if let Some(stripped) = t.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            if stripped.len() == 17 && stripped.starts_with("7656") && stripped.chars().all(|c| c.is_ascii_digit()) {
                cur_id = Some(stripped.to_string());
                if fallback.is_none() {
                    fallback = cur_id.clone();
                }
                continue;
            }
        }
        if t.to_lowercase().contains("\"mostrecent\"") && t.contains("\"1\"") {
            if let Some(id) = cur_id.clone() {
                return Some(id);
            }
        }
    }
    fallback
}

#[derive(Debug, Default)]
struct SteamAppMeta {
    name: String,
    app_type: String,
    developer: Option<String>,
    release_year: Option<String>,
}

fn read_u32_le(data: &[u8], pos: &mut usize) -> Option<u32> {
    let b = data.get(*pos..*pos + 4)?;
    *pos += 4;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn read_u64_le(data: &[u8], pos: &mut usize) -> Option<u64> {
    let b = data.get(*pos..*pos + 8)?;
    *pos += 8;
    Some(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}

fn read_cstr<'a>(data: &'a [u8], pos: &mut usize) -> Option<&'a str> {
    let rem = data.get(*pos..)?;
    let nul = rem.iter().position(|&b| b == 0)?;
    let s = std::str::from_utf8(&rem[..nul]).ok().unwrap_or("");
    *pos += nul + 1;
    Some(s)
}

fn read_vdf_key<'a>(data: &'a [u8], pos: &mut usize, str_table: Option<&'a [String]>) -> Option<&'a str> {
    if let Some(tbl) = str_table {
        let idx = read_u32_le(data, pos)? as usize;
        Some(tbl.get(idx).map(|s| s.as_str()).unwrap_or(""))
    } else {
        read_cstr(data, pos)
    }
}

fn walk_bin_vdf_section(
    data: &[u8],
    pos: &mut usize,
    end: usize,
    str_table: Option<&[String]>,
    in_common: bool,
    out: &mut SteamAppMeta,
) -> bool {
    while *pos < end {
        let tag = data[*pos];
        *pos += 1;
        if tag == 0x08 {
            return true;
        }
        let Some(key) = read_vdf_key(data, pos, str_table) else {
            return false;
        };
        match tag {
            0x00 => {
                let child_common = in_common || key.eq_ignore_ascii_case("common");
                if !walk_bin_vdf_section(data, pos, end, str_table, child_common, out) {
                    return false;
                }
            }
            0x01 => {
                let Some(val) = read_cstr(data, pos) else {
                    return false;
                };
                if in_common {
                    if key.eq_ignore_ascii_case("name") && out.name.is_empty() {
                        out.name = val.trim().to_string();
                    } else if key.eq_ignore_ascii_case("type") && out.app_type.is_empty() {
                        out.app_type = val.trim().to_lowercase();
                    } else if key.eq_ignore_ascii_case("developer") && out.developer.is_none() && !val.trim().is_empty() {
                        out.developer = Some(val.trim().to_string());
                    }
                }
            }
            0x02 => {
                let Some(val) = read_u32_le(data, pos) else {
                    return false;
                };
                if in_common && key.eq_ignore_ascii_case("steam_release_date") && out.release_year.is_none() && val > 800_000_000 {
                    out.release_year = epoch_to_year(val as i64);
                }
            }
            0x03 | 0x04 | 0x05 => {
                if *pos + 4 > end {
                    return false;
                }
                *pos += 4;
            }
            0x06 => {
                // UTF-16LE NUL-terminated string
                while *pos + 1 < end {
                    let ch = u16::from_le_bytes([data[*pos], data[*pos + 1]]);
                    *pos += 2;
                    if ch == 0 {
                        break;
                    }
                }
            }
            0x07 | 0x0A => {
                if *pos + 8 > end {
                    return false;
                }
                *pos += 8;
            }
            _ => return false,
        }
    }
    true
}

/// Faz parsing do `Steam\appcache\appinfo.vdf` (v39 `0x07564427`, v40 `0x07564428`, v41 `0x07564429`).
fn parse_steam_appinfo(data: &[u8]) -> HashMap<u32, SteamAppMeta> {
    let mut map = HashMap::new();
    if data.len() < 16 {
        return map;
    }
    let mut pos = 0usize;
    let Some(magic) = read_u32_le(data, &mut pos) else {
        return map;
    };
    let _universe = read_u32_le(data, &mut pos);
    let (has_bin_hash, str_table): (bool, Option<Vec<String>>) = match magic {
        0x0756_4427 => (false, None),
        0x0756_4428 => (true, None),
        0x0756_4429 => {
            let Some(off) = read_u64_le(data, &mut pos) else {
                return map;
            };
            let off = off as usize;
            if off + 4 > data.len() {
                return map;
            }
            let mut spos = off;
            let count = read_u32_le(data, &mut spos).unwrap_or(0) as usize;
            let mut tbl = Vec::with_capacity(count.min(100_000));
            for _ in 0..count {
                let Some(s) = read_cstr(data, &mut spos) else {
                    break;
                };
                tbl.push(s.to_string());
            }
            (true, Some(tbl))
        }
        _ => return map,
    };

    // Tamanho fixo do cabeçalho por app dentro do bloco `size`:
    // state(4) + last_update(4) + access_token(8) + sha1(20) + change_num(4) [+ bin_sha1(20)] = 40 ou 60 bytes
    let entry_hdr_len = if has_bin_hash { 60 } else { 40 };

    while pos + 8 <= data.len() {
        let Some(appid) = read_u32_le(data, &mut pos) else {
            break;
        };
        if appid == 0 {
            break;
        }
        let Some(size) = read_u32_le(data, &mut pos) else {
            break;
        };
        let entry_end = pos.saturating_add(size as usize);
        if entry_end > data.len() || (size as usize) <= entry_hdr_len {
            break;
        }
        let mut vdf_pos = pos + entry_hdr_len;
        let mut meta = SteamAppMeta::default();
        walk_bin_vdf_section(data, &mut vdf_pos, entry_end, str_table.as_deref(), false, &mut meta);
        if !meta.name.is_empty() {
            map.insert(appid, meta);
        }
        pos = entry_end;
    }
    map
}

/// Coleta appIDs + tempo jogado (minutos) de `userdata/*/config/localconfig.vdf` e `librarycache/*.json`.
fn collect_local_steam_appids(steam_dir: &Path) -> HashMap<u32, u64> {
    let mut apps: HashMap<u32, u64> = HashMap::new();
    let userdata = steam_dir.join("userdata");
    let Ok(users) = fs::read_dir(userdata) else {
        return apps;
    };
    for u in users.flatten() {
        let cfg_dir = u.path().join("config");
        if let Ok(lc) = fs::read_to_string(cfg_dir.join("localconfig.vdf")) {
            let mut cur_app: Option<u32> = None;
            let mut brace_depth_at_app: i32 = 0;
            let mut depth: i32 = 0;
            let mut in_apps_block = false;
            let mut apps_depth: i32 = 0;
            for raw_line in lc.lines() {
                let t = raw_line.trim();
                if t == "{" {
                    depth += 1;
                    continue;
                }
                if t == "}" {
                    depth -= 1;
                    if in_apps_block && depth < apps_depth {
                        in_apps_block = false;
                        cur_app = None;
                    } else if cur_app.is_some() && depth < brace_depth_at_app {
                        cur_app = None;
                    }
                    continue;
                }
                if t.eq_ignore_ascii_case("\"apps\"") {
                    in_apps_block = true;
                    apps_depth = depth + 1;
                    continue;
                }
                if in_apps_block && depth == apps_depth {
                    if let Some(id_s) = t.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                        if let Ok(id) = id_s.parse::<u32>() {
                            if id > 0 {
                                cur_app = Some(id);
                                brace_depth_at_app = depth + 1;
                                apps.entry(id).or_insert(0);
                            }
                        }
                    }
                } else if let Some(aid) = cur_app {
                    let low = t.to_lowercase();
                    if low.starts_with("\"playtime\"") {
                        let rest = t[10..].trim().trim_matches('"');
                        if let Ok(mins) = rest.parse::<u64>() {
                            let e = apps.entry(aid).or_insert(0);
                            if mins > *e {
                                *e = mins;
                            }
                        }
                    }
                }
            }
        }
        if let Ok(rd) = fs::read_dir(cfg_dir.join("librarycache")) {
            for f in rd.flatten() {
                let fname = f.file_name().to_string_lossy().to_string();
                if let Some(stem) = fname.strip_suffix(".json") {
                    if let Ok(id) = stem.parse::<u32>() {
                        if id > 0 {
                            apps.entry(id).or_insert(0);
                        }
                    }
                }
            }
        }
    }
    apps
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct SteamOwnedCache {
    fetched_at: i64,
    steam_id: String,
    games: Vec<SteamOwnedCacheItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SteamOwnedCacheItem {
    appid: u32,
    name: String,
    #[serde(default)]
    playtime_mins: u64,
}

fn load_steam_owned_cache() -> SteamOwnedCache {
    let p = store::root().join("steam_owned_cache.json");
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_steam_owned_cache(c: &SteamOwnedCache) {
    let p = store::root().join("steam_owned_cache.json");
    if let Ok(txt) = serde_json::to_string_pretty(c) {
        let _ = fs::write(p, txt);
    }
}

/// Sincroniza a lista online da conta Steam (via Steam Web API se houver chave ou perfil público XML)
/// e grava no cache local `steam_owned_cache.json`. Nunca bloqueia a abertura do app.
pub fn refresh_steam_online_cache(cfg: &LibraryIntegrationsConfig) -> usize {
    if !cfg.steam || !cfg.import_uninstalled {
        return 0;
    }
    let steam_id = if !cfg.steam_id.trim().is_empty() {
        cfg.steam_id.trim().to_string()
    } else if let Some(auto) = detect_steam_id64() {
        auto
    } else {
        return 0;
    };

    let mut items = Vec::new();
    let key = cfg.steam_api_key.trim();
    if !key.is_empty() {
        let path = format!(
            "/IPlayerService/GetOwnedGames/v1/?key={key}&steamid={steam_id}&include_appinfo=1&include_played_free_games=1&format=json"
        );
        if let Some(body) = https_get("api.steampowered.com", &path) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
                if let Some(arr) = v["response"]["games"].as_array() {
                    for g in arr {
                        let appid = g["appid"].as_u64().unwrap_or(0) as u32;
                        let name = g["name"].as_str().unwrap_or("").trim().to_string();
                        let mins = g["playtime_forever"].as_u64().unwrap_or(0);
                        if appid > 0 && !name.is_empty() {
                            items.push(SteamOwnedCacheItem {
                                appid,
                                name,
                                playtime_mins: mins,
                            });
                        }
                    }
                }
            }
        }
    }

    if items.is_empty() {
        let path = format!("/profiles/{steam_id}/games/?tab=all&xml=1");
        if let Some(xml) = https_get("steamcommunity.com", &path) {
            let mut rest = xml.as_str();
            while let Some(s) = rest.find("<game>") {
                rest = &rest[s + 6..];
                let Some(e) = rest.find("</game>") else { break };
                let block = &rest[..e];
                rest = &rest[e + 7..];
                let appid = extract_xml_tag(block, "appID")
                    .and_then(|x| x.parse::<u32>().ok())
                    .unwrap_or(0);
                let name = extract_xml_tag(block, "name").unwrap_or_default();
                let hrs = extract_xml_tag(block, "hoursOnRecord")
                    .and_then(|x| x.replace(',', "").parse::<f64>().ok())
                    .unwrap_or(0.0);
                if appid > 0 && !name.is_empty() {
                    items.push(SteamOwnedCacheItem {
                        appid,
                        name,
                        playtime_mins: (hrs * 60.0).round() as u64,
                    });
                }
            }
        }
    }

    if !items.is_empty() {
        save_steam_owned_cache(&SteamOwnedCache {
            fetched_at: chrono::Utc::now().timestamp(),
            steam_id,
            games: items.clone(),
        });
    }
    items.len()
}

fn extract_xml_tag(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let s = block.find(&open)? + open.len();
    let e = block[s..].find(&close)?;
    let raw = block[s..s + e].trim();
    let clean = raw
        .strip_prefix("<![CDATA[")
        .and_then(|x| x.strip_suffix("]]>"))
        .unwrap_or(raw)
        .trim();
    (!clean.is_empty()).then(|| clean.to_string())
}

pub fn steam_uninstalled() -> Vec<Game> {
    let mut out = Vec::new();
    let mut by_id: HashMap<u32, Game> = HashMap::new();

    // 1. Cache local da Steam (appinfo.vdf + localconfig.vdf + librarycache) — funciona mesmo em perfil privado
    if let Some(root) = steam_root() {
        let local_ids = collect_local_steam_appids(&root);
        if !local_ids.is_empty() {
            let appinfo = fs::read(root.join(r"appcache\appinfo.vdf"))
                .map(|b| parse_steam_appinfo(&b))
                .unwrap_or_default();
            for (appid, mins) in local_ids {
                let id_str = appid.to_string();
                if STEAM_IGNORE.contains(&id_str.as_str()) {
                    continue;
                }
                let Some(meta) = appinfo.get(&appid) else {
                    continue;
                };
                if meta.app_type != "game" || meta.name.is_empty() || is_non_game_title(&meta.name) {
                    continue;
                }
                by_id.insert(
                    appid,
                    Game {
                        id: format!("steam:{appid}"),
                        name: meta.name.clone(),
                        launcher: "Steam".into(),
                        install_dir: String::new(),
                        installed: false,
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
                        developer: meta.developer.clone(),
                        release_year: meta.release_year.clone(),
                        playtime_mins: mins,
                    },
                );
            }
        }
    }

    // 2. Mescla cache online (Steam Web API / perfil público) quando disponível
    let cached = load_steam_owned_cache();
    for item in cached.games {
        let id_str = item.appid.to_string();
        if STEAM_IGNORE.contains(&id_str.as_str()) || is_non_game_title(&item.name) {
            continue;
        }
        by_id
            .entry(item.appid)
            .and_modify(|g| {
                if item.playtime_mins > g.playtime_mins {
                    g.playtime_mins = item.playtime_mins;
                }
            })
            .or_insert_with(|| Game {
                id: format!("steam:{}", item.appid),
                name: item.name,
                launcher: "Steam".into(),
                install_dir: String::new(),
                installed: false,
                cover_url: Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{}/library_600x900.jpg",
                    item.appid
                )),
                hero_url: Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{}/library_hero.jpg",
                    item.appid
                )),
                square_url: None,
                exe_path: None,
                launch_args: Vec::new(),
                custom: false,
                genres: Vec::new(),
                developer: None,
                release_year: None,
                playtime_mins: item.playtime_mins,
            });
    }

    out.extend(by_id.into_values());
    out
}

// =========================================================================
// 4. EA DESKTOP HISTORICAL / UNINSTALLED (`ProgramData\EA Desktop\InstallData`)
// =========================================================================

pub fn ea_uninstalled() -> Vec<Game> {
    let mut out = Vec::new();
    let dir = Path::new(r"C:\ProgramData\EA Desktop\InstallData");
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for e in entries.flatten() {
        if !e.path().is_dir() {
            continue;
        }
        let raw_name = e.file_name().to_string_lossy().trim().to_string();
        let low = raw_name.to_lowercase();
        if raw_name.is_empty()
            || low.contains("event")
            || low.contains("beta")
            || low.contains("trial")
            || is_non_game_title(&raw_name)
        {
            continue;
        }
        // Tenta extrair offerId das subpastas (ex.: `base-Origin.SFT.50.0001248`)
        let offer_id = fs::read_dir(e.path())
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .find_map(|sub| {
                let s = sub.file_name().to_string_lossy().to_string();
                s.strip_prefix("base-").map(|x| x.to_string())
            })
            .unwrap_or_else(|| raw_name.to_lowercase().replace(' ', "_"));
        out.push(Game {
            id: format!("ea:{offer_id}"),
            name: raw_name,
            launcher: "EA app".into(),
            install_dir: String::new(),
            installed: false,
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

// =========================================================================
// 5. GOG GALAXY 2.0 LOCAL DATABASE (`galaxy-2.0.db` via `winsqlite3.dll`)
// =========================================================================

fn map_gog_platform(prefix: &str) -> Option<(&'static str, &'static str)> {
    match prefix {
        "gog" => Some(("GOG", "gog")),
        "steam" => Some(("Steam", "steam")),
        "epic" => Some(("Epic Games", "epic")),
        "uplay" => Some(("Ubisoft Connect", "ubisoft")),
        "battlenet" => Some(("Battle.net", "battlenet")),
        "origin" | "ea" => Some(("EA app", "ea")),
        "xboxone" | "xbox" => Some(("Xbox", "xbox")),
        "rockstar" => Some(("Rockstar", "rockstar")),
        "amazon" => Some(("Amazon Games", "amazon")),
        "itch" => Some(("itch.io", "itch")),
        "bethesda" => Some(("Bethesda", "bethesda")),
        "humble" => Some(("Humble", "humble")),
        // Ignora consoles (psn, nintendo, apple, etc.)
        _ => None,
    }
}

pub fn gog_galaxy_library(cfg: &LibraryIntegrationsConfig) -> Vec<Game> {
    let mut out = Vec::new();
    let db_path = Path::new(r"C:\ProgramData\GOG.com\Galaxy\storage\galaxy-2.0.db");
    let Some(db) = ReadOnlyDb::open(db_path) else {
        return out;
    };

    let sql = "SELECT lr.releaseKey, \
               MAX(CASE WHEN gpt.type = 'title' THEN gp.value END), \
               MAX(CASE WHEN gpt.type = 'originalTitle' THEN gp.value END), \
               MAX(CASE WHEN gpt.type = 'originalImages' THEN gp.value END), \
               MAX(CASE WHEN gpt.type = 'storeImages' THEN gp.value END), \
               MAX(CASE WHEN gpt.type = 'meta' THEN gp.value END), \
               MAX(CASE WHEN gpt.type = 'originalMeta' THEN gp.value END) \
               FROM LibraryReleases lr \
               LEFT JOIN GamePieces gp ON lr.releaseKey = gp.releaseKey \
               LEFT JOIN GamePieceTypes gpt ON gp.gamePieceTypeId = gpt.id \
               GROUP BY lr.releaseKey";

    for row in db.query_rows(sql) {
        let Some(rkey) = row.first().and_then(|v| v.as_deref()) else {
            continue;
        };
        let Some((plat_prefix, ext_id)) = rkey.split_once('_') else {
            continue;
        };
        let Some((launcher, id_prefix)) = map_gog_platform(plat_prefix) else {
            continue;
        };
        if !launcher_enabled(launcher, cfg) {
            continue;
        }

        let title = row
            .get(1)
            .and_then(|v| v.as_deref())
            .and_then(parse_json_title)
            .or_else(|| row.get(2).and_then(|v| v.as_deref()).and_then(parse_json_title))
            .unwrap_or_default();
        if title.is_empty() || is_non_game_title(&title) {
            continue;
        }

        let (mut cover, mut hero) = row
            .get(3)
            .and_then(|v| v.as_deref())
            .map(parse_gog_images)
            .unwrap_or((None, None));
        if cover.is_none() || hero.is_none() {
            if let Some((c2, h2)) = row.get(4).and_then(|v| v.as_deref()).map(parse_gog_images) {
                if cover.is_none() {
                    cover = c2;
                }
                if hero.is_none() {
                    hero = h2;
                }
            }
        }
        if id_prefix == "steam" && cover.is_none() && ext_id.chars().all(|c| c.is_ascii_digit()) {
            cover = Some(format!(
                "https://cdn.cloudflare.steamstatic.com/steam/apps/{ext_id}/library_600x900.jpg"
            ));
        }

        let meta_raw = row
            .get(5)
            .and_then(|v| v.as_deref())
            .or_else(|| row.get(6).and_then(|v| v.as_deref()));
        let (developer, genres, release_year) = meta_raw.map(parse_gog_meta).unwrap_or_default();

        out.push(Game {
            id: format!("{id_prefix}:{ext_id}"),
            name: title,
            launcher: launcher.into(),
            install_dir: String::new(),
            installed: false,
            cover_url: cover,
            hero_url: hero,
            square_url: None,
            exe_path: None,
            launch_args: Vec::new(),
            custom: false,
            genres,
            developer,
            release_year,
            playtime_mins: 0,
        });
    }
    out
}

fn parse_json_title(raw: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let t = v["title"].as_str()?.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn parse_gog_images(raw: &str) -> (Option<String>, Option<String>) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
        return (None, None);
    };
    let cover = v["verticalCover"]
        .as_str()
        .or_else(|| v["boxArtImage"].as_str())
        .filter(|s| s.starts_with("http"))
        .map(|s| s.to_string());
    let hero = v["background"]
        .as_str()
        .filter(|s| s.starts_with("http"))
        .map(|s| s.to_string());
    (cover, hero)
}

fn parse_gog_meta(raw: &str) -> (Option<String>, Vec<String>, Option<String>) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
        return (None, Vec::new(), None);
    };
    let dev = v["developers"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|d| d.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let genres = dedup_genres(
        v["genres"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|g| g.as_str().map(|s| s.to_string())),
    );
    let year = v["releaseDate"].as_i64().and_then(epoch_to_year);
    (dev, genres, year)
}

// =========================================================================
// 6. PLAYNITE LOCAL DATABASE (`%APPDATA%\Playnite\library\*.db` — LiteDB v4 BSON)
// =========================================================================

fn map_playnite_plugin(uuid: &str) -> Option<(&'static str, &'static str)> {
    match uuid.to_lowercase().as_str() {
        "cb91dfc9-b977-43bf-8e70-55f46e410fab" => Some(("Steam", "steam")),
        "00000002-dbd1-46c6-b5d0-b1ba559d10e4" => Some(("Epic Games", "epic")),
        "aebe8b7c-6dc3-4a66-af31-e7375c6b5e9e" => Some(("GOG", "gog")),
        "85dd7072-2f20-4e76-a007-41035e390724" => Some(("EA app", "ea")),
        "c2f038e5-8b92-4877-91f1-da9094155fc5" => Some(("Ubisoft Connect", "ubisoft")),
        "7e4fbb5e-2ae3-48d4-8ba0-6b30e7a4e287" => Some(("Xbox", "xbox")),
        "e3c26a3d-d695-4cb7-a769-5ff7612c7edd" => Some(("Battle.net", "battlenet")),
        "402674cd-4af6-4886-b6ec-0e695bfa0688" => Some(("Amazon Games", "amazon")),
        "00000001-ebe8-4d30-a0bc-1a7c24c0a42a" => Some(("itch.io", "itch")),
        "96e8c4bc-ec5c-4c8b-87e7-18ee5a690626" => Some(("Humble", "humble")),
        "88409022-088a-4de8-805a-fdbac291f00a" => Some(("Rockstar", "rockstar")),
        "317a5e2e-eac1-48bc-adb3-fb9e321afd3f" => Some(("Riot Games", "riot")),
        _ => None,
    }
}

fn format_guid_le(b: &[u8]) -> String {
    if b.len() != 16 {
        return String::new();
    }
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    format!(
        "{d1:08x}-{d2:04x}-{d3:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

#[derive(Debug, Default)]
struct BsonDoc {
    id: String,
    strings: HashMap<String, String>,
    bools: HashMap<String, bool>,
    ints: HashMap<String, i64>,
    guid_arrays: HashMap<String, Vec<String>>,
}

fn parse_bson_guid_array(buf: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    if buf.len() < 5 {
        return out;
    }
    let mut cur = 4usize;
    let end = buf.len();
    while cur < end.saturating_sub(1) {
        let t = buf[cur];
        cur += 1;
        if t == 0 {
            break;
        }
        let Some(z) = buf[cur..end].iter().position(|&b| b == 0) else {
            break;
        };
        cur += z + 1;
        match t {
            5 => {
                if cur + 5 > end {
                    break;
                }
                let blen = u32::from_le_bytes([buf[cur], buf[cur + 1], buf[cur + 2], buf[cur + 3]]) as usize;
                cur += 5; // len + subtype
                if cur + blen > end {
                    break;
                }
                if blen == 16 {
                    out.push(format_guid_le(&buf[cur..cur + 16]));
                }
                cur += blen;
            }
            2 => {
                if cur + 4 > end {
                    break;
                }
                let slen = u32::from_le_bytes([buf[cur], buf[cur + 1], buf[cur + 2], buf[cur + 3]]) as usize;
                cur += 4 + slen;
            }
            _ => break,
        }
    }
    out
}

fn parse_bson_doc(buf: &[u8]) -> Option<BsonDoc> {
    if buf.len() < 5 {
        return None;
    }
    let dlen = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    if dlen < 5 || dlen > buf.len() {
        return None;
    }
    let mut doc = BsonDoc::default();
    let mut cur = 4usize;
    let end = dlen;
    while cur < end.saturating_sub(1) {
        let t = buf[cur];
        cur += 1;
        if t == 0 {
            break;
        }
        let z = buf[cur..end].iter().position(|&b| b == 0)?;
        let key = std::str::from_utf8(&buf[cur..cur + z]).ok().unwrap_or("").to_string();
        cur += z + 1;
        match t {
            1 => {
                cur = cur.checked_add(8)?;
            }
            2 => {
                if cur + 4 > end {
                    break;
                }
                let slen = u32::from_le_bytes([buf[cur], buf[cur + 1], buf[cur + 2], buf[cur + 3]]) as usize;
                cur += 4;
                if slen == 0 || cur + slen > end {
                    break;
                }
                if let Ok(s) = std::str::from_utf8(&buf[cur..cur + slen - 1]) {
                    doc.strings.insert(key, s.to_string());
                }
                cur += slen;
            }
            3 => {
                if cur + 4 > end {
                    break;
                }
                let sublen = u32::from_le_bytes([buf[cur], buf[cur + 1], buf[cur + 2], buf[cur + 3]]) as usize;
                if sublen < 5 || cur + sublen > end {
                    break;
                }
                cur += sublen;
            }
            4 => {
                if cur + 4 > end {
                    break;
                }
                let sublen = u32::from_le_bytes([buf[cur], buf[cur + 1], buf[cur + 2], buf[cur + 3]]) as usize;
                if sublen < 5 || cur + sublen > end {
                    break;
                }
                if matches!(key.as_str(), "GenreIds" | "DeveloperIds") {
                    doc.guid_arrays
                        .insert(key, parse_bson_guid_array(&buf[cur..cur + sublen]));
                }
                cur += sublen;
            }
            5 => {
                if cur + 5 > end {
                    break;
                }
                let blen = u32::from_le_bytes([buf[cur], buf[cur + 1], buf[cur + 2], buf[cur + 3]]) as usize;
                cur += 5; // blen + subtype
                if cur + blen > end {
                    break;
                }
                if blen == 16 {
                    let g = format_guid_le(&buf[cur..cur + 16]);
                    if key == "_id" {
                        doc.id = g;
                    } else {
                        doc.strings.insert(key, g);
                    }
                }
                cur += blen;
            }
            7 => {
                cur = cur.checked_add(12)?;
            }
            8 => {
                if cur >= end {
                    break;
                }
                doc.bools.insert(key, buf[cur] != 0);
                cur += 1;
            }
            9 => {
                if cur + 8 > end {
                    break;
                }
                let v = i64::from_le_bytes(buf[cur..cur + 8].try_into().ok()?);
                doc.ints.insert(key, v);
                cur += 8;
            }
            10 => {}
            16 => {
                if cur + 4 > end {
                    break;
                }
                let v = i32::from_le_bytes(buf[cur..cur + 4].try_into().ok()?) as i64;
                doc.ints.insert(key, v);
                cur += 4;
            }
            18 => {
                if cur + 8 > end {
                    break;
                }
                let v = i64::from_le_bytes(buf[cur..cur + 8].try_into().ok()?);
                doc.ints.insert(key, v);
                cur += 8;
            }
            _ => break,
        }
    }
    Some(doc)
}

/// Lê documentos BSON de um arquivo LiteDB v4 (`pageSize = 4096`, `DataPage = 4`, `ExtendPage = 5`).
fn read_litedb4_docs(path: &Path) -> Vec<BsonDoc> {
    const PAGE_SIZE: usize = 4096;
    const HEADER_SIZE: usize = 25;
    let Ok(data) = fs::read(path) else {
        return Vec::new();
    };
    if data.len() < PAGE_SIZE * 2 || !data[..64].windows(16).any(|w| w == b"This is a LiteDB") {
        return Vec::new();
    }
    let page_count = data.len() / PAGE_SIZE;
    let mut docs = Vec::new();

    for pno in 1..page_count {
        let base = pno * PAGE_SIZE;
        let page = &data[base..base + PAGE_SIZE];
        let ptype = page[4];
        if ptype != 4 {
            continue;
        }
        let item_count = u16::from_le_bytes([page[13], page[14]]) as usize;
        if item_count == 0 || item_count > 512 {
            continue;
        }
        let mut cursor = HEADER_SIZE;
        for _ in 0..item_count {
            if cursor + 8 > PAGE_SIZE {
                break;
            }
            // DataBlock em LiteDB v4: index(u16) + extendPageID(u32) + dataLen(u16) + bytes[dataLen]
            let _block_idx = u16::from_le_bytes([page[cursor], page[cursor + 1]]);
            let extend_pid = u32::from_le_bytes([
                page[cursor + 2],
                page[cursor + 3],
                page[cursor + 4],
                page[cursor + 5],
            ]);
            let chunk_len = u16::from_le_bytes([page[cursor + 6], page[cursor + 7]]) as usize;
            cursor += 8;
            if cursor + chunk_len > PAGE_SIZE {
                break;
            }
            if extend_pid == u32::MAX {
                if chunk_len >= 5 {
                    if let Some(doc) = parse_bson_doc(&page[cursor..cursor + chunk_len]) {
                        docs.push(doc);
                    }
                }
            } else {
                // Reconstitui documento estendido através das ExtendPages (ptype == 5)
                let mut combined = Vec::with_capacity(chunk_len + PAGE_SIZE);
                if chunk_len > 0 {
                    combined.extend_from_slice(&page[cursor..cursor + chunk_len]);
                }
                let mut next_pid = extend_pid as usize;
                let mut hops = 0usize;
                while next_pid != (u32::MAX as usize) && next_pid < page_count && hops < 32 {
                    hops += 1;
                    let ep = &data[next_pid * PAGE_SIZE..(next_pid + 1) * PAGE_SIZE];
                    if ep[4] != 5 {
                        break;
                    }
                    let ep_next = u32::from_le_bytes([ep[9], ep[10], ep[11], ep[12]]) as usize;
                    let ep_used = u16::from_le_bytes([ep[13], ep[14]]) as usize;
                    let take = ep_used.min(PAGE_SIZE - HEADER_SIZE);
                    combined.extend_from_slice(&ep[HEADER_SIZE..HEADER_SIZE + take]);
                    next_pid = ep_next;
                }
                if combined.len() >= 5 {
                    if let Some(doc) = parse_bson_doc(&combined) {
                        docs.push(doc);
                    }
                }
            }
            cursor += chunk_len;
        }
    }
    docs
}

fn read_litedb4_id_name_map(path: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for doc in read_litedb4_docs(path) {
        if !doc.id.is_empty() {
            if let Some(name) = doc.strings.get("Name").filter(|s| !s.trim().is_empty()) {
                out.insert(doc.id, name.trim().to_string());
            }
        }
    }
    out
}

pub fn playnite_library(cfg: &LibraryIntegrationsConfig) -> Vec<Game> {
    let mut out = Vec::new();
    if !cfg.sync_playnite {
        return out;
    }
    let Ok(roaming) = std::env::var("APPDATA") else {
        return out;
    };
    let lib_dir = PathBuf::from(roaming).join(r"Playnite\library");
    let games_db = lib_dir.join("games.db");
    if !games_db.is_file() {
        return out;
    }

    let genre_map = read_litedb4_id_name_map(&lib_dir.join("genres.db"));
    let company_map = read_litedb4_id_name_map(&lib_dir.join("companies.db"));

    for doc in read_litedb4_docs(&games_db) {
        if doc.bools.get("Hidden").copied().unwrap_or(false) {
            continue;
        }
        let Some(plugin_id) = doc.strings.get("PluginId").map(|s| s.as_str()) else {
            continue;
        };
        let Some((launcher, id_prefix)) = map_playnite_plugin(plugin_id) else {
            continue;
        };
        if !launcher_enabled(launcher, cfg) {
            continue;
        }
        let name = doc
            .strings
            .get("Name")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if name.is_empty() || is_non_game_title(&name) {
            continue;
        }
        let game_id = doc
            .strings
            .get("GameId")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| doc.id.clone());
        if game_id.is_empty() {
            continue;
        }

        let genres = dedup_genres(
            doc.guid_arrays
                .get("GenreIds")
                .into_iter()
                .flatten()
                .filter_map(|gid| genre_map.get(gid).cloned()),
        );
        let developer = doc
            .guid_arrays
            .get("DeveloperIds")
            .and_then(|v| v.first())
            .and_then(|cid| company_map.get(cid).cloned());
        let release_year = doc.strings.get("ReleaseDate").and_then(|rd| {
            let y = rd.split('-').next().unwrap_or("");
            (y.len() == 4 && y.chars().all(|c| c.is_ascii_digit())).then(|| y.to_string())
        });
        let playtime_mins = doc
            .ints
            .get("Playtime")
            .copied()
            .unwrap_or(0)
            .max(0) as u64
            / 60;

        let mut cover = doc
            .strings
            .get("CoverImage")
            .filter(|s| s.starts_with("http"))
            .cloned();
        let mut hero = doc
            .strings
            .get("BackgroundImage")
            .filter(|s| s.starts_with("http"))
            .cloned();
        if id_prefix == "steam" && game_id.chars().all(|c| c.is_ascii_digit()) {
            if cover.is_none() {
                cover = Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{game_id}/library_600x900.jpg"
                ));
            }
            if hero.is_none() {
                hero = Some(format!(
                    "https://cdn.cloudflare.steamstatic.com/steam/apps/{game_id}/library_hero.jpg"
                ));
            }
        }

        out.push(Game {
            id: format!("{id_prefix}:{game_id}"),
            name,
            launcher: launcher.into(),
            install_dir: String::new(),
            installed: false,
            cover_url: cover,
            hero_url: hero,
            square_url: None,
            exe_path: None,
            launch_args: Vec::new(),
            custom: false,
            genres,
            developer,
            release_year,
            playtime_mins,
        });
    }
    out
}

// =========================================================================
// 6B. BATTLE.NET (`%APPDATA%\Battle.net\Battle.net.config`) & UBISOFT NATIVO
// =========================================================================

fn map_battlenet_code(code: &str) -> Option<(&'static str, &'static str)> {
    match code.to_lowercase().as_str() {
        "d1" => Some(("d1", "Diablo")),
        "osi" => Some(("osi", "Diablo II: Resurrected")),
        "diablo3" | "d3" => Some(("d3", "Diablo III")),
        "fenris" => Some(("fenris", "Diablo IV")),
        "anbs" => Some(("anbs", "Diablo Immortal")),
        "wow" => Some(("wow", "World of Warcraft")),
        "wow_classic" | "wow_classic_era" => Some(("wow_classic", "World of Warcraft Classic")),
        "pro" => Some(("pro", "Overwatch 2")),
        "wtcg" => Some(("wtcg", "Hearthstone")),
        "hero" => Some(("hero", "Heroes of the Storm")),
        "s1" => Some(("s1", "StarCraft")),
        "s2" => Some(("s2", "StarCraft II")),
        "w3" => Some(("w3", "Warcraft III: Reforged")),
        "wlby" => Some(("wlby", "Crash Bandicoot 4: It's About Time")),
        "rtro" => Some(("rtro", "Blizzard Arcade Collection")),
        "viper" => Some(("viper", "Call of Duty: Black Ops 4")),
        "odin" => Some(("odin", "Call of Duty: Modern Warfare")),
        "zeus" => Some(("zeus", "Call of Duty: Black Ops Cold War")),
        "fore" => Some(("fore", "Call of Duty: Vanguard")),
        "auks" => Some(("auks", "Call of Duty")),
        _ => None,
    }
}

pub fn parse_battlenet_config_json(json_str: &str) -> Vec<Game> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return Vec::new();
    };
    let Some(games_obj) = v["Games"].as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (key, _) in games_obj {
        let Some((id, title)) = map_battlenet_code(key) else {
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        out.push(Game {
            id: format!("battlenet:{id}"),
            name: title.into(),
            launcher: "Battle.net".into(),
            install_dir: String::new(),
            installed: false,
            cover_url: None,
            hero_url: None,
            square_url: None,
            exe_path: None,
            launch_args: Vec::new(),
            custom: false,
            genres: Vec::new(),
            developer: Some("Blizzard Entertainment".into()),
            release_year: None,
            playtime_mins: 0,
        });
    }
    out
}

pub fn battlenet_uninstalled() -> Vec<Game> {
    let Ok(roaming) = std::env::var("APPDATA") else {
        return Vec::new();
    };
    let p = PathBuf::from(roaming).join(r"Battle.net\Battle.net.config");
    let Ok(text) = fs::read_to_string(p) else {
        return Vec::new();
    };
    parse_battlenet_config_json(&text)
}

/// Lê o cache `Ubisoft Game Launcher\cache\configuration\configurations` quando disponível em YAML texto.
pub fn ubisoft_uninstalled() -> Vec<Game> {
    let Ok(local) = std::env::var("LOCALAPPDATA") else {
        return Vec::new();
    };
    let p = PathBuf::from(local).join(r"Ubisoft Game Launcher\cache\configuration\configurations");
    let Ok(bytes) = fs::read(p) else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for block in text.split("root:\n").skip(1) {
        let Some(name) = block.lines().find_map(|l| {
            let t = l.trim();
            t.strip_prefix("name:").map(|v| v.trim().trim_matches('"').to_string())
        }) else {
            continue;
        };
        if name.len() < 2 || name.eq_ignore_ascii_case("l1") || is_non_game_title(&name) {
            continue;
        }
        let uplay_id = block
            .lines()
            .find_map(|l| {
                let t = l.trim();
                t.strip_prefix("uplay_id:").map(|v| v.trim().trim_matches('"').to_string())
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| norm_title_key(&name));
        if !seen.insert(uplay_id.clone()) {
            continue;
        }
        out.push(Game {
            id: format!("ubisoft:{uplay_id}"),
            name,
            launcher: "Ubisoft Connect".into(),
            install_dir: String::new(),
            installed: false,
            cover_url: None,
            hero_url: None,
            square_url: None,
            exe_path: None,
            launch_args: Vec::new(),
            custom: false,
            genres: Vec::new(),
            developer: Some("Ubisoft".into()),
            release_year: None,
            playtime_mins: 0,
        });
    }
    out
}

// =========================================================================
// 7. MERGE & DEDUPLICATION (Installed sempre vence e recebe metadados)
// =========================================================================

pub fn norm_title_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn enrich_game_from_catalog(dst: &mut Game, src: &Game) {
    if dst.cover_url.is_none() && src.cover_url.is_some() {
        dst.cover_url = src.cover_url.clone();
    }
    if dst.hero_url.is_none() && src.hero_url.is_some() {
        dst.hero_url = src.hero_url.clone();
    }
    if dst.square_url.is_none() && src.square_url.is_some() {
        dst.square_url = src.square_url.clone();
    }
    if dst.developer.is_none() && src.developer.is_some() {
        dst.developer = src.developer.clone();
    }
    if dst.release_year.is_none() && src.release_year.is_some() {
        dst.release_year = src.release_year.clone();
    }
    if dst.genres.is_empty() && !src.genres.is_empty() {
        dst.genres = src.genres.clone();
    }
    if src.playtime_mins > dst.playtime_mins {
        dst.playtime_mins = src.playtime_mins;
    }
}

/// Leitor local nativo do Rockstar Games Launcher (`Documents\Rockstar Games\Launcher\launcher*.log`).
pub fn rockstar_uninstalled() -> Vec<Game> {
    let Ok(profile) = std::env::var("USERPROFILE") else {
        return Vec::new();
    };
    let dir = PathBuf::from(profile).join(r"Documents\Rockstar Games\Launcher");
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for entry in rd.flatten() {
        let fname = entry.file_name().to_string_lossy().to_lowercase();
        if !fname.starts_with("launcher") || !fname.ends_with(".log") {
            continue;
        }
        let Ok(txt) = fs::read_to_string(entry.path()) else {
            continue;
        };
        for g in parse_rockstar_launcher_log(&txt) {
            if seen.insert(g.id.to_lowercase()) {
                out.push(g);
            }
        }
    }
    out
}

fn parse_rockstar_launcher_log(log_text: &str) -> Vec<Game> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for line in log_text.lines() {
        let code = if let Some((_, rest)) = line.split_once("Using build collection for ") {
            rest.split_whitespace().next().unwrap_or("")
        } else if line.contains("on branch ") && !line.to_lowercase().contains("launcher") {
            line.split("] ")
                .last()
                .and_then(|s| s.split(':').next())
                .map(str::trim)
                .unwrap_or("")
        } else {
            continue;
        };
        let Some((slug, name)) = crate::store_connectors::map_rockstar_title(code) else {
            continue;
        };
        let id = format!("rockstar:{slug}");
        if !seen.insert(id.to_lowercase()) {
            continue;
        }
        out.push(Game {
            id,
            name: name.into(),
            launcher: "Rockstar".into(),
            install_dir: String::new(),
            installed: false,
            cover_url: None,
            hero_url: None,
            square_url: None,
            exe_path: None,
            launch_args: Vec::new(),
            custom: false,
            genres: Vec::new(),
            developer: Some("Rockstar Games".into()),
            release_year: None,
            playtime_mins: 0,
        });
    }
    out
}

/// Mescla jogos não instalados vindos das contas conectadas nativamente e dos catálogos locais
/// (Steam, Epic, GOG, EA, Ubisoft, Xbox, Battle.net, Rockstar, Amazon, itch.io e Playnite opcional)
/// com os jogos já instalados sem duplicar — enriquecendo capas/banners/gêneros dos já detectados.
pub fn merge_uninstalled_catalog(installed_games: &mut Vec<Game>, cfg: &LibraryIntegrationsConfig) {
    if !cfg.import_uninstalled {
        return;
    }
    let mut catalog = crate::store_connectors::load_all_cached_games(cfg);
    if cfg.steam {
        catalog.extend(steam_uninstalled());
    }
    if cfg.epic {
        catalog.extend(epic_uninstalled());
    }
    if cfg.ea {
        catalog.extend(ea_uninstalled());
    }
    if cfg.battlenet {
        catalog.extend(battlenet_uninstalled());
    }
    if cfg.ubisoft {
        catalog.extend(ubisoft_uninstalled());
    }
    if cfg.rockstar {
        catalog.extend(rockstar_uninstalled());
    }
    catalog.extend(gog_galaxy_library(cfg));
    if cfg.sync_playnite {
        catalog.extend(playnite_library(cfg));
    }

    // Índices rápidos sobre os jogos já presentes (id exato e (launcher, título normalizado))
    let mut idx_by_id: HashMap<String, usize> = HashMap::new();
    let mut idx_by_lt: HashMap<(String, String), usize> = HashMap::new();
    let mut installed_titles: HashMap<String, usize> = HashMap::new();

    for (i, g) in installed_games.iter().enumerate() {
        idx_by_id.insert(g.id.to_lowercase(), i);
        let tk = norm_title_key(&g.name);
        if !tk.is_empty() {
            idx_by_lt.insert((g.launcher.to_lowercase(), tk.clone()), i);
            if g.installed {
                installed_titles.entry(tk).or_insert(i);
            }
        }
    }

    for item in catalog {
        if !launcher_enabled(&item.launcher, cfg) {
            continue;
        }
        let id_low = item.id.to_lowercase();
        let tk = norm_title_key(&item.name);
        if tk.len() < 2 {
            continue;
        }
        let lt_key = (item.launcher.to_lowercase(), tk.clone());

        if let Some(&pos) = idx_by_id.get(&id_low).or_else(|| idx_by_lt.get(&lt_key)) {
            enrich_game_from_catalog(&mut installed_games[pos], &item);
            continue;
        }
        // Se o jogo já estiver instalado na mesma máquina (ex.: GTA V via Rockstar/Steam ou BF6 via EA),
        // enriquece o instalado e evita duplicar o mesmo título quando id/launcher diferem só por nome
        if let Some(&pos) = installed_titles.get(&tk) {
            if installed_games[pos].launcher.eq_ignore_ascii_case(&item.launcher) {
                enrich_game_from_catalog(&mut installed_games[pos], &item);
                continue;
            }
        }

        let pos = installed_games.len();
        idx_by_id.insert(id_low, pos);
        idx_by_lt.insert(lt_key, pos);
        installed_games.push(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_base64_and_parses_epic_catcache() {
        let sample = r#"[
          {
            "id": "abc123",
            "title": "Alan Wake 2",
            "developer": "Remedy Entertainment",
            "categories": [{"path": "games"}],
            "releaseInfo": [{"appId": "Aw2App"}],
            "keyImages": [
              {"type": "DieselGameBoxTall", "url": "https://cdn.example/tall.jpg"},
              {"type": "DieselGameBox", "url": "https://cdn.example/wide.jpg"}
            ]
          },
          {
            "id": "dlc1",
            "title": "Alan Wake 2 Deluxe Upgrade",
            "mainGameItem": {"id": "abc123"},
            "categories": [{"path": "games"}]
          },
          {
            "id": "eng1",
            "title": "Unreal Engine 5",
            "categories": [{"path": "engines"}]
          }
        ]"#;
        // Verifica decode_base64 simples
        assert_eq!(decode_base64(b"SGVsbG8=").unwrap(), b"Hello");
        let parsed = parse_epic_catcache_json(sample);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "epic:Aw2App");
        assert_eq!(parsed[0].name, "Alan Wake 2");
        assert!(!parsed[0].installed);
        assert_eq!(parsed[0].cover_url.as_deref(), Some("https://cdn.example/tall.jpg"));
        assert_eq!(parsed[0].hero_url.as_deref(), Some("https://cdn.example/wide.jpg"));
        assert_eq!(parsed[0].developer.as_deref(), Some("Remedy Entertainment"));
    }

    #[test]
    fn parses_battlenet_config_games_natively() {
        let sample = r#"{
            "Games": {
                "battle_net": { "ServerUid": "battle.net" },
                "fenris": { "ServerUid": "fenris" },
                "diablo3": { "ServerUid": "diablo3" },
                "osi": { "ServerUid": "osi" }
            }
        }"#;
        let out = parse_battlenet_config_json(sample);
        let names: Vec<&str> = out.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(out.len(), 3);
        assert!(names.contains(&"Diablo IV"));
        assert!(names.contains(&"Diablo III"));
        assert!(names.contains(&"Diablo II: Resurrected"));
    }

    #[test]
    fn merges_uninstalled_without_duplicating_installed() {
        let mut games = vec![Game {
            id: "steam:292030".into(),
            name: "The Witcher 3: Wild Hunt".into(),
            launcher: "Steam".into(),
            install_dir: r"C:\Games\Witcher3".into(),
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
        }];
        let extra = Game {
            id: "steam:292030".into(),
            name: "The Witcher 3: Wild Hunt".into(),
            launcher: "Steam".into(),
            install_dir: String::new(),
            installed: false,
            cover_url: Some("https://cdn/cover.jpg".into()),
            hero_url: Some("https://cdn/hero.jpg".into()),
            square_url: None,
            exe_path: None,
            launch_args: Vec::new(),
            custom: false,
            genres: vec!["RPG".into()],
            developer: Some("CD PROJEKT RED".into()),
            release_year: Some("2015".into()),
            playtime_mins: 420,
        };
        enrich_game_from_catalog(&mut games[0], &extra);
        assert!(games[0].installed);
        assert_eq!(games[0].cover_url.as_deref(), Some("https://cdn/cover.jpg"));
        assert_eq!(games[0].playtime_mins, 420);
        assert_eq!(games[0].genres, vec!["RPG"]);
    }

    #[test]
    fn smoke_reads_real_local_integrations_fast() {
        let t0 = std::time::Instant::now();
        let epic = epic_uninstalled();
        let steam = steam_uninstalled();
        let cfg = LibraryIntegrationsConfig::default();
        let gog = gog_galaxy_library(&cfg);
        let pn = playnite_library(&cfg);
        println!(
            "local sync in {:?}: epic={}, steam={}, gog_galaxy={}, playnite={}",
            t0.elapsed(),
            epic.len(),
            steam.len(),
            gog.len(),
            pn.len()
        );
    }
}
