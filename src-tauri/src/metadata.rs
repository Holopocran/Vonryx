//! Busca e cacheia metadados dos jogos (capa, gênero, desenvolvedora, ano) via APIs públicas da Steam e GOG.
//! Usa WinHTTP nativo do Windows (zero dependências extras, respeita proxy/TLS do sistema).

use crate::games::Game;
use crate::store;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;

const CACHE_SCHEMA: u8 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GameMetadata {
    pub cover_url: Option<String>,
    #[serde(default)]
    pub hero_url: Option<String>,
    pub genres: Vec<String>,
    pub developer: Option<String>,
    pub release_year: Option<String>,
    #[serde(default)]
    pub schema_v: u8,
}

/// Enriquece uma lista de jogos aplicando o cache local imediatamente.
pub fn apply_cached(games: &mut [Game]) {
    let cache = store::load_metadata_cache();
    for g in games {
        if let Some(m) = cache.get(&g.id) {
            merge(g, m);
        }
    }
}

/// Busca online apenas os jogos que ainda não estão no cache (ou em esquema antigo) e salva o cache atualizado.
/// Chama `on_step` a cada jogo atualizado para a interface preencher capas/gêneros ao vivo.
pub fn enrich_missing<F: Fn(&[Game])>(games: &mut [Game], on_step: F) -> bool {
    let mut cache = store::load_metadata_cache();
    let mut changed = false;

    for i in 0..games.len() {
        let id = games[i].id.clone();
        if let Some(m) = cache.get(&id) {
            if m.schema_v >= CACHE_SCHEMA {
                merge(&mut games[i], m);
                continue;
            }
        }
        if let Some(mut meta) = fetch_for_game(&games[i]) {
            meta.schema_v = CACHE_SCHEMA;
            merge(&mut games[i], &meta);
            cache.insert(id, meta);
            changed = true;
            let _ = store::save_metadata_cache(&cache);
            on_step(games);
        }
    }
    changed
}

fn merge(g: &mut Game, m: &GameMetadata) {
    if let Some(c) = &m.cover_url {
        if !c.is_empty() {
            g.cover_url = Some(c.clone());
        }
    }
    if let Some(h) = &m.hero_url {
        if !h.is_empty() {
            g.hero_url = Some(h.clone());
        }
    }
    if g.genres.is_empty() {
        g.genres = m.genres.clone();
    }
    if g.developer.is_none() {
        g.developer = m.developer.clone();
    }
    if g.release_year.is_none() {
        g.release_year = m.release_year.clone();
    }
}

fn fetch_for_game(g: &Game) -> Option<GameMetadata> {
    if let Some(appid) = g.id.strip_prefix("steam:") {
        return fetch_steam_details(appid);
    }
    if let Some(gog_id) = g.id.strip_prefix("gog:") {
        if let Some(m) = fetch_gog_details(gog_id) {
            return Some(m);
        }
    }
    // Ubisoft, EA, Epic, Battle.net e jogos manuais: busca na Steam Store com verificação de similaridade
    if let Some(appid) = search_steam_appid(&g.name) {
        return fetch_steam_details(&appid);
    }
    None
}

/// Busca os assets oficiais com hash da Steam (capa vertical 600x900 real + banner hero) — essencial para jogos 2024–2026+ como BF6.
fn fetch_steam_assets(appid: &str) -> (Option<String>, Option<String>) {
    let input = format!(
        "{{\"ids\":[{{\"appid\":{appid}}}],\"context\":{{\"language\":\"portuguese\",\"country_code\":\"BR\"}},\"data_request\":{{\"include_assets\":true}}}}"
    );
    let path = format!("/IStoreBrowseService/GetItems/v1/?input_json={}", url_encode(&input));
    let Some(body) = https_get("api.steampowered.com", &path) else {
        return (None, None);
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else {
        return (None, None);
    };
    let assets = &v["response"]["store_items"][0]["assets"];
    let Some(fmt) = assets["asset_url_format"].as_str() else {
        return (None, None);
    };
    let make_url = |file: &str| {
        format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/{}",
            fmt.replace("${FILENAME}", file)
        )
    };
    let cover = assets["library_capsule_2x"]
        .as_str()
        .or_else(|| assets["library_capsule"].as_str())
        .map(make_url);
    let hero = assets["library_hero_2x"]
        .as_str()
        .or_else(|| assets["library_hero"].as_str())
        .or_else(|| assets["header_2x"].as_str())
        .or_else(|| assets["header"].as_str())
        .map(make_url);
    (cover, hero)
}

fn fetch_steam_details(appid: &str) -> Option<GameMetadata> {
    let (browse_cover, browse_hero) = fetch_steam_assets(appid);
    let path = format!(
        "/api/appdetails?appids={appid}&l=portuguese&filters=basic,genres,release_date,developers"
    );
    let body = https_get("store.steampowered.com", &path)?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let entry = v.get(appid)?;
    if !entry["success"].as_bool().unwrap_or(false) {
        return None;
    }
    let data = &entry["data"];
    let genres: Vec<String> = data["genres"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x["description"].as_str().map(String::from))
                .take(3)
                .collect()
        })
        .unwrap_or_default();
    let developer = data["developers"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|d| d.as_str())
        .map(String::from);
    let release_year = data["release_date"]["date"].as_str().and_then(extract_year);

    let cover_url = browse_cover.or_else(|| {
        let legacy = format!("/steam/apps/{appid}/library_600x900.jpg");
        if https_head_valid_image("cdn.cloudflare.steamstatic.com", &legacy) {
            Some(format!("https://cdn.cloudflare.steamstatic.com{legacy}"))
        } else {
            data["header_image"].as_str().map(String::from)
        }
    });
    let hero_url = browse_hero.or_else(|| data["header_image"].as_str().map(String::from));

    Some(GameMetadata {
        cover_url,
        hero_url,
        genres,
        developer,
        release_year,
        schema_v: CACHE_SCHEMA,
    })
}

fn fetch_gog_details(gog_id: &str) -> Option<GameMetadata> {
    let body = https_get("api.gog.com", &format!("/v2/games/{gog_id}"))?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let norm = |u: &str| if u.starts_with("//") { format!("https:{u}") } else { u.to_string() };
    let cover_url = v["_links"]["boxArtImage"]["href"]
        .as_str()
        .or_else(|| v["_links"]["icon"]["href"].as_str())
        .map(norm);
    let hero_url = v["_links"]["backgroundImage"]["href"]
        .as_str()
        .or_else(|| v["_links"]["galaxyBackgroundImage"]["href"].as_str())
        .map(norm);
    let developer = v["_embedded"]["developers"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|d| d["name"].as_str())
        .map(String::from);
    let genres: Vec<String> = v["_embedded"]["tags"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x["name"].as_str().map(String::from))
                .take(3)
                .collect()
        })
        .unwrap_or_default();
    let release_year = v["_embedded"]["product"]["globalReleaseDate"]
        .as_str()
        .and_then(extract_year);

    if cover_url.is_none() && developer.is_none() && genres.is_empty() {
        return None;
    }
    Some(GameMetadata {
        cover_url,
        hero_url,
        genres,
        developer,
        release_year,
        schema_v: CACHE_SCHEMA,
    })
}

fn search_steam_appid(name: &str) -> Option<String> {
    let cleaned = clean_query(name);
    if cleaned.len() < 2 {
        return None;
    }
    let path = format!(
        "/api/storesearch/?term={}&l=portuguese&cc=BR",
        url_encode(&cleaned)
    );
    let body = https_get("store.steampowered.com", &path)?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let items = v["items"].as_array()?;

    let q_tokens = tokenize(&cleaned);
    let mut best: Option<(f64, String)> = None;

    for item in items {
        if item["type"].as_str() != Some("app") {
            continue;
        }
        let Some(id) = item["id"].as_u64() else { continue };
        let Some(cand) = item["name"].as_str() else { continue };
        let cand_low = cand.to_lowercase();
        // Evita DLCs, trilhas sonoras e pacotes cosméticos
        if cand_low.contains("soundtrack")
            || cand_low.contains("season pass")
            || cand_low.contains("deluxe pack")
            || cand_low.contains("shortcut")
            || cand_low.contains("pacote ")
            || cand_low.contains("conjunto ")
        {
            continue;
        }
        let score = similarity(&q_tokens, &tokenize(cand));
        if score >= 0.65 && best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, id.to_string()));
        }
    }
    best.map(|(_, id)| id)
}

fn clean_query(name: &str) -> String {
    let mut s = name
        .replace('™', "")
        .replace('®', "")
        .replace('©', "")
        .replace('’', "'")
        .replace('—', " ")
        .replace(" - ", " ");
    for suffix in ["Remastered", "Director's Cut", "Enhanced Edition"] {
        if let Some(i) = s.to_lowercase().find(&suffix.to_lowercase()) {
            if i > 4 {
                s.truncate(i);
            }
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn tokenize(s: &str) -> HashSet<String> {
    s.to_lowercase()
        .replace('™', "")
        .replace('®', "")
        .replace('\'', "")
        .replace('’', "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !matches!(*w, "tom" | "clancys" | "the" | "of" | "and"))
        .map(String::from)
        .collect()
}

fn similarity(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let common = a.intersection(b).count() as f64;
    (2.0 * common) / (a.len() + b.len()) as f64
}

fn extract_year(s: &str) -> Option<String> {
    for part in s.split(|c: char| !c.is_ascii_digit()) {
        if part.len() == 4 {
            if let Ok(y) = part.parse::<u32>() {
                if (1985..=2035).contains(&y) {
                    return Some(part.to_string());
                }
            }
        }
    }
    None
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// ---------- WinHTTP nativo do Windows ----------

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        psz_agent: *const u16,
        dw_access_type: u32,
        psz_proxy: *const u16,
        psz_proxy_bypass: *const u16,
        dw_flags: u32,
    ) -> *mut c_void;
    fn WinHttpSetTimeouts(
        h_internet: *mut c_void,
        resolve: i32,
        connect: i32,
        send: i32,
        receive: i32,
    ) -> i32;
    fn WinHttpConnect(
        h_session: *mut c_void,
        pswz_server_name: *const u16,
        n_server_port: u16,
        dw_reserved: u32,
    ) -> *mut c_void;
    fn WinHttpOpenRequest(
        h_connect: *mut c_void,
        pwsz_verb: *const u16,
        pwsz_object_name: *const u16,
        pwsz_version: *const u16,
        pwsz_referrer: *const u16,
        ppwsz_accept_types: *const *const u16,
        dw_flags: u32,
    ) -> *mut c_void;
    fn WinHttpSendRequest(
        h_request: *mut c_void,
        lpsz_headers: *const u16,
        dw_headers_length: u32,
        lp_optional: *mut c_void,
        dw_optional_length: u32,
        dw_total_length: u32,
        dw_context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(h_request: *mut c_void, lp_reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        h_request: *mut c_void,
        dw_info_level: u32,
        pwsz_name: *const u16,
        lp_buffer: *mut c_void,
        lpdw_buffer_length: *mut u32,
        lpdw_index: *mut u32,
    ) -> i32;
    fn WinHttpQueryDataAvailable(h_request: *mut c_void, lpdw_number_of_bytes_available: *mut u32) -> i32;
    fn WinHttpReadData(
        h_request: *mut c_void,
        lp_buffer: *mut c_void,
        dw_number_of_bytes_to_read: u32,
        lpdw_number_of_bytes_read: *mut u32,
    ) -> i32;
    fn WinHttpCloseHandle(h_internet: *mut c_void) -> i32;
}

const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn https_request(host: &str, path: &str, verb: &str, read_body: bool) -> Option<(u32, u32, String)> {
    let agent = wide("VONRYX/0.1");
    let host_w = wide(host);
    let path_w = wide(path);
    let verb_w = wide(verb);
    unsafe {
        let session = WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        if session.is_null() {
            return None;
        }
        WinHttpSetTimeouts(session, 4000, 4000, 4000, 6000);
        let conn = WinHttpConnect(session, host_w.as_ptr(), 443, 0);
        if conn.is_null() {
            WinHttpCloseHandle(session);
            return None;
        }
        let req = WinHttpOpenRequest(
            conn,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            WinHttpCloseHandle(conn);
            WinHttpCloseHandle(session);
            return None;
        }
        let sent = WinHttpSendRequest(req, std::ptr::null(), 0, std::ptr::null_mut(), 0, 0, 0) != 0
            && WinHttpReceiveResponse(req, std::ptr::null_mut()) != 0;

        let mut status: u32 = 0;
        let mut content_len: u32 = 0;
        let mut sz = std::mem::size_of::<u32>() as u32;
        if sent {
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                &mut status as *mut u32 as *mut c_void,
                &mut sz,
                std::ptr::null_mut(),
            );
            let mut lsz = std::mem::size_of::<u32>() as u32;
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                &mut content_len as *mut u32 as *mut c_void,
                &mut lsz,
                std::ptr::null_mut(),
            );
        }

        let mut bytes = Vec::new();
        if sent && read_body && status == 200 {
            let mut avail: u32 = 0;
            while WinHttpQueryDataAvailable(req, &mut avail) != 0 && avail > 0 {
                let mut chunk = vec![0u8; avail as usize];
                let mut read: u32 = 0;
                if WinHttpReadData(req, chunk.as_mut_ptr() as *mut c_void, avail, &mut read) == 0 || read == 0 {
                    break;
                }
                bytes.extend_from_slice(&chunk[..read as usize]);
                if bytes.len() > 2 * 1024 * 1024 {
                    break;
                }
            }
        }
        WinHttpCloseHandle(req);
        WinHttpCloseHandle(conn);
        WinHttpCloseHandle(session);

        if !sent {
            return None;
        }
        Some((status, content_len, String::from_utf8_lossy(&bytes).into_owned()))
    }
}

const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;

fn https_get(host: &str, path: &str) -> Option<String> {
    let (status, _, body) = https_request(host, path, "GET", true)?;
    (status == 200).then_some(body)
}

/// Garante que a imagem existe (200 OK) e não é o placeholder cinza de ~1,6 KB da Steam.
fn https_head_valid_image(host: &str, path: &str) -> bool {
    https_request(host, path, "HEAD", false).is_some_and(|(s, len, _)| s == 200 && len >= 5000)
}

pub type MetadataCache = HashMap<String, GameMetadata>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn similarity_distinguishes_sequels_and_rejects_unrelated() {
        let div1 = tokenize("Tom Clancy's The Division");
        assert!(similarity(&div1, &tokenize("Tom Clancy’s The Division™")) > 0.99);
        assert!(
            similarity(&div1, &tokenize("Tom Clancy’s The Division™"))
                > similarity(&div1, &tokenize("Tom Clancy’s The Division® 2"))
        );
        assert!(similarity(&tokenize("XIII"), &tokenize("FINAL FANTASY XIII")) < 0.65);
    }

    #[test]
    fn extracts_release_year() {
        assert_eq!(extract_year("10 out. 2025"), Some("2025".into()));
        assert_eq!(extract_year("2020-11-10T00:00:00+01:00"), Some("2020".into()));
    }
}
