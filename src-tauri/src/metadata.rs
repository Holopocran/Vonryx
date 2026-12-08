//! Busca e cacheia metadados dos jogos (capa, banner, gênero, desenvolvedora, ano)
//! a partir de múltiplas fontes configuráveis no app:
//! - Gratuitas integradas: Steam Store, Xbox / Microsoft Store, GOG Catalog e CheapShark.
//! - Opcionais (com chave gratuita do usuário em Ajustes): SteamGridDB e RAWG.io.
//!
//! Usa WinHTTP nativo do Windows (zero dependências extras, respeita proxy/TLS do sistema).

use crate::games::Game;
use crate::logger;
use crate::store::{self, MetadataSourcesConfig};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;

const CACHE_SCHEMA: u8 = 4;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GameMetadata {
    pub cover_url: Option<String>,
    #[serde(default)]
    pub hero_url: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    pub developer: Option<String>,
    pub release_year: Option<String>,
    #[serde(default)]
    pub schema_v: u8,
    #[serde(default)]
    pub source: Option<String>,
    /// True quando escolhido/editado manualmente pelo usuário (protegido contra sobrescrita automática).
    #[serde(default)]
    pub manual: bool,
    /// Tile quadrado 1:1 oficial de console (Xbox BoxArt, PlayStation, Nintendo eShop ou SteamGridDB).
    #[serde(default)]
    pub square_url: Option<String>,
    /// True depois que a busca de tile quadrado já foi tentada (evita reconsultas a cada inicialização).
    #[serde(default)]
    pub square_checked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataCandidate {
    pub source: String,
    pub title: String,
    pub cover_url: Option<String>,
    pub hero_url: Option<String>,
    pub genres: Vec<String>,
    pub developer: Option<String>,
    pub release_year: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RefreshSummary {
    pub updated: usize,
    pub total: usize,
    pub missing: usize,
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

/// Busca online apenas os jogos que ainda não estão no cache (ou em esquema antigo / sem capa)
/// e salva o cache atualizado. Chama `on_step` a cada jogo atualizado.
pub fn enrich_missing<F: Fn(&[Game])>(games: &mut [Game], on_step: F) -> bool {
    enrich_with_options(games, false, on_step).updated > 0
}

/// Busca online apenas o que estiver faltando (capa, banner, estúdio, gêneros, ano),
/// pulando quem já está completo e preservando tudo que o jogo já possui (e qualquer edição manual).
pub fn enrich_with_options<F: Fn(&[Game])>(games: &mut [Game], force: bool, on_step: F) -> RefreshSummary {
    let cfg = store::load_config().metadata_sources;
    let mut cache = store::load_metadata_cache();
    let mut updated = 0usize;

    for i in 0..games.len() {
        // Não dispara HTTP em massa na inicialização para centenas de jogos não instalados
        // (eles já trazem capa/banner/gêneros direto do catálogo local Steam/Epic/GOG/Playnite).
        if !games[i].installed {
            if let Some(m) = cache.get(&games[i].id) {
                merge(&mut games[i], m);
            }
            continue;
        }
        let id = games[i].id.clone();
        let existing = cache.get(&id).cloned();
        if let Some(ref m) = existing {
            if m.manual || (!force && m.schema_v >= CACHE_SCHEMA && has_complete_art(m)) {
                // Metadados completos: busca apenas o tile quadrado 1:1 de console uma única vez
                let mut m2 = m.clone();
                if !m2.square_checked || (force && !m2.manual) {
                    m2.square_checked = true;
                    let (sq, hr) = fetch_console_art(&games[i], &cfg);
                    if let Some(sq) = sq {
                        m2.square_url = Some(sq);
                        updated += 1;
                    }
                    if m2.hero_url.as_deref().is_none_or(|s| s.is_empty()) {
                        if let Some(hr) = hr {
                            m2.hero_url = Some(hr);
                        }
                    }
                    cache.insert(id.clone(), m2.clone());
                    let _ = store::save_metadata_cache(&cache);
                    merge(&mut games[i], &m2);
                    on_step(games);
                } else {
                    merge(&mut games[i], &m2);
                }
                continue;
            }
        }
        if let Some(fetched) = fetch_for_game(&games[i], &cfg) {
            let mut meta = match (&existing, force) {
                (Some(prev), false) => fill_missing_fields(prev.clone(), fetched),
                _ => fetched,
            };
            meta.schema_v = CACHE_SCHEMA;
            meta.manual = false;
            if meta.square_url.is_none() || force {
                let (sq, hr) = fetch_console_art(&games[i], &cfg);
                if let Some(sq) = sq {
                    meta.square_url = Some(sq);
                }
                if meta.hero_url.as_deref().is_none_or(|s| s.is_empty()) {
                    if let Some(hr) = hr {
                        meta.hero_url = Some(hr);
                    }
                }
            }
            meta.square_checked = true;
            let changed = existing.as_ref().is_none_or(|prev| {
                prev.cover_url != meta.cover_url
                    || prev.hero_url != meta.hero_url
                    || prev.square_url != meta.square_url
                    || prev.developer != meta.developer
                    || prev.release_year != meta.release_year
                    || prev.genres != meta.genres
            });
            merge(&mut games[i], &meta);
            cache.insert(id, meta);
            if changed {
                updated += 1;
            }
            let _ = store::save_metadata_cache(&cache);
            on_step(games);
        } else {
            let mut m2 = existing.clone().unwrap_or_default();
            if !m2.square_checked || (!m2.manual && m2.square_url.is_none() && m2.schema_v < CACHE_SCHEMA) || (force && !m2.manual) {
                m2.square_checked = true;
                m2.schema_v = CACHE_SCHEMA;
                let (sq, hr) = fetch_console_art(&games[i], &cfg);
                let mut changed = false;
                if let Some(sq) = sq {
                    m2.square_url = Some(sq);
                    changed = true;
                }
                if m2.hero_url.as_deref().is_none_or(|s| s.is_empty()) {
                    if let Some(hr) = hr {
                        m2.hero_url = Some(hr);
                        changed = true;
                    }
                }
                cache.insert(id, m2.clone());
                let _ = store::save_metadata_cache(&cache);
                merge(&mut games[i], &m2);
                if changed {
                    updated += 1;
                }
                on_step(games);
            } else if existing.is_some() {
                merge(&mut games[i], &m2);
            }
        }
    }

    let missing = games
        .iter()
        .filter(|g| g.installed && g.cover_url.as_deref().is_none_or(|c| c.is_empty()))
        .count();

    RefreshSummary {
        updated,
        total: games.len(),
        missing,
    }
}

/// Salva metadados escolhidos ou editados manualmente para um jogo específico.
pub fn save_manual_for_game(game_id: &str, mut meta: GameMetadata) -> Result<(), String> {
    let mut cache = store::load_metadata_cache();
    meta.cover_url = meta.cover_url.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    meta.hero_url = meta.hero_url.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    meta.developer = meta.developer.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    meta.release_year = meta.release_year.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    meta.genres = meta
        .genres
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(4)
        .collect();
    meta.schema_v = CACHE_SCHEMA;
    meta.manual = true;
    cache.insert(game_id.to_string(), meta);
    store::save_metadata_cache(&cache)
}

/// Busca candidatos em todas as fontes ativas em paralelo para escolha interativa rápida (~1–2s).
pub fn search_candidates(query: &str) -> Vec<MetadataCandidate> {
    let cleaned = clean_query(query);
    if cleaned.len() < 2 {
        return Vec::new();
    }
    let started = std::time::Instant::now();
    let cfg = store::load_config().metadata_sources;
    let mut out: Vec<MetadataCandidate> = std::thread::scope(|s| {
        let h_steam = cfg.steam.then(|| s.spawn(|| search_steam_candidates(&cleaned, 4)));
        let h_xbox = cfg.xbox.then(|| s.spawn(|| search_xbox_candidates(&cleaned, 4)));
        let h_gog = cfg.gog.then(|| s.spawn(|| search_gog_candidates(&cleaned, 3)));
        let h_lb = cfg.launchbox.then(|| s.spawn(|| search_launchbox_candidates(&cleaned, 4)));
        let sgdb_key = cfg.steamgriddb_key.trim();
        let h_sgdb = (!sgdb_key.is_empty()).then(|| s.spawn(|| search_steamgriddb_candidates(&cleaned, sgdb_key, 3)));
        let rawg_key = cfg.rawg_key.trim();
        let h_rawg = (!rawg_key.is_empty()).then(|| s.spawn(|| search_rawg_candidates(&cleaned, rawg_key, 3)));

        let mut acc = Vec::new();
        for h in [h_steam, h_xbox, h_gog, h_lb, h_sgdb, h_rawg].into_iter().flatten() {
            if let Ok(items) = h.join() {
                acc.extend(items);
            }
        }
        acc
    });

    let q_tokens = tokenize(&cleaned);
    out.sort_by(|a, b| {
        let sa = match_score(&q_tokens, &tokenize(&a.title)) + if a.cover_url.is_some() { 0.15 } else { 0.0 };
        let sb = match_score(&q_tokens, &tokenize(&b.title)) + if b.cover_url.is_some() { 0.15 } else { 0.0 };
        sb.total_cmp(&sa)
    });

    // Deduplica entradas idênticas da mesma fonte
    let mut seen = HashSet::new();
    out.retain(|c| seen.insert(format!("{}:{}", c.source, c.title.to_lowercase())));
    out.truncate(12);
    logger::info(
        "METADATA",
        format!(
            "busca interativa '{}' -> {} candidato(s) em {}ms",
            cleaned,
            out.len(),
            started.elapsed().as_millis()
        ),
    );
    out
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
    if let Some(s) = &m.square_url {
        if !s.is_empty() {
            g.square_url = Some(s.clone());
        }
    }
    if m.manual || g.genres.is_empty() {
        if !m.genres.is_empty() || m.manual {
            g.genres = m.genres.clone();
        }
    }
    if m.manual || g.developer.is_none() {
        if m.developer.is_some() || m.manual {
            g.developer = m.developer.clone();
        }
    }
    if m.manual || g.release_year.is_none() {
        if m.release_year.is_some() || m.manual {
            g.release_year = m.release_year.clone();
        }
    }
}

fn fill_missing_fields(mut base: GameMetadata, extra: GameMetadata) -> GameMetadata {
    if base.cover_url.as_deref().is_none_or(|s| s.is_empty()) {
        base.cover_url = extra.cover_url;
    }
    if base.hero_url.as_deref().is_none_or(|s| s.is_empty()) {
        base.hero_url = extra.hero_url;
    }
    if base.square_url.as_deref().is_none_or(|s| s.is_empty()) {
        base.square_url = extra.square_url;
    }
    if base.genres.is_empty() {
        base.genres = extra.genres;
    }
    if base.developer.is_none() {
        base.developer = extra.developer;
    }
    if base.release_year.is_none() {
        base.release_year = extra.release_year;
    }
    base
}

fn has_complete_art(m: &GameMetadata) -> bool {
    m.cover_url.as_deref().is_some_and(|s| !s.is_empty())
        && m.hero_url.as_deref().is_some_and(|s| !s.is_empty())
        && m.developer.is_some()
}

fn fetch_for_game(g: &Game, cfg: &MetadataSourcesConfig) -> Option<GameMetadata> {
    let mut best: Option<GameMetadata> = None;

    let absorb = |cur: &mut Option<GameMetadata>, next: Option<GameMetadata>| {
        if let Some(n) = next {
            *cur = Some(match cur.take() {
                Some(b) => fill_missing_fields(b, n),
                None => n,
            });
        }
    };

    // 1. Fontes diretas pelo ID nativo do launcher
    let is_minecraft_java = g.id.starts_with("minecraft:");
    if is_minecraft_java {
        // Minecraft Java não está na Steam (buscar na Steam retornaria Minecraft Dungeons/Legends)
        if cfg.launchbox {
            absorb(&mut best, search_launchbox_best("Minecraft"));
        }
        if cfg.xbox && best.as_ref().is_none_or(|m| !has_complete_art(m)) {
            absorb(&mut best, search_xbox_best("Minecraft"));
        }
        if best.as_ref().is_some_and(has_complete_art) {
            return best;
        }
    }
    if cfg.steam {
        if let Some(appid) = g.id.strip_prefix("steam:") {
            absorb(&mut best, fetch_steam_details(appid));
        }
    }
    if cfg.gog {
        if let Some(gog_id) = g.id.strip_prefix("gog:") {
            absorb(&mut best, fetch_gog_details(gog_id));
        }
    }
    if cfg.xbox && g.id.starts_with("xbox:") {
        absorb(&mut best, search_xbox_best(&g.name));
    }

    if best.as_ref().is_some_and(has_complete_art) {
        return best;
    }

    // 2. Busca por nome em todas as fontes gratuitas habilitadas
    if cfg.steam && !g.id.starts_with("steam:") && !is_minecraft_java {
        if let Some(appid) = search_steam_appid(&g.name) {
            absorb(&mut best, fetch_steam_details(&appid));
        }
    }
    if best.as_ref().is_some_and(has_complete_art) {
        return best;
    }

    if cfg.xbox && !g.id.starts_with("xbox:") && !is_minecraft_java {
        absorb(&mut best, search_xbox_best(&g.name));
    }
    if best.as_ref().is_some_and(has_complete_art) {
        return best;
    }

    if cfg.gog && !g.id.starts_with("gog:") && !is_minecraft_java {
        absorb(&mut best, search_gog_best(&g.name));
    }
    if best.as_ref().is_some_and(has_complete_art) {
        return best;
    }

    if cfg.launchbox && !is_minecraft_java && best.as_ref().is_none_or(|m| !has_complete_art(m)) {
        absorb(&mut best, search_launchbox_best(&g.name));
    }
    if best.as_ref().is_some_and(has_complete_art) {
        return best;
    }

    if cfg.cheapshark && !is_minecraft_java && best.as_ref().is_none_or(|m| m.cover_url.is_none()) {
        absorb(&mut best, search_cheapshark_best(&g.name, cfg.steam));
    }
    if best.as_ref().is_some_and(has_complete_art) {
        return best;
    }

    // 3. Fontes opcionais configuradas pelo usuário (chaves gratuitas)
    let sgdb_key = cfg.steamgriddb_key.trim();
    if !sgdb_key.is_empty() && best.as_ref().is_none_or(|m| m.cover_url.is_none() || m.hero_url.is_none()) {
        absorb(&mut best, search_steamgriddb_best(&g.name, sgdb_key));
    }

    let rawg_key = cfg.rawg_key.trim();
    if !rawg_key.is_empty() && best.as_ref().is_none_or(|m| !has_complete_art(m)) {
        absorb(&mut best, search_rawg_best(&g.name, rawg_key));
    }

    if let Some(ref m) = best {
        logger::info(
            "METADATA",
            format!(
                "encontrado {} via {} (capa={}, dev={})",
                g.name,
                m.source.as_deref().unwrap_or("?"),
                m.cover_url.is_some(),
                m.developer.as_deref().unwrap_or("-")
            ),
        );
    }
    best
}

// ---------- Steam Store ----------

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
        source: Some("Steam".into()),
        manual: false,
        square_url: None,
        square_checked: false,
    })
}

fn query_variants(name: &str) -> Vec<String> {
    let cleaned = clean_query(name);
    if cleaned.len() < 2 {
        return Vec::new();
    }
    let mut variants = vec![cleaned.clone()];
    if let Some((left, _)) = cleaned.split_once(':') {
        let l = left.trim();
        if l.len() >= 4 && !variants.iter().any(|v| v.eq_ignore_ascii_case(l)) {
            variants.push(l.to_string());
        }
    }
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    if words.len() >= 3 {
        let shorter = words[..words.len() - 1].join(" ");
        if shorter.len() >= 4 && !variants.iter().any(|v| v.eq_ignore_ascii_case(&shorter)) {
            variants.push(shorter);
        }
    }
    variants
}

fn is_dlc_or_pack(cand_low: &str) -> bool {
    cand_low.contains("soundtrack")
        || cand_low.contains("season pass")
        || cand_low.contains("deluxe pack")
        || cand_low.contains("shortcut")
        || cand_low.contains("pacote ")
        || cand_low.contains("conjunto ")
        || cand_low.contains("bundle")
        || cand_low.contains("add-on")
        || cand_low.contains("starter pack")
        || cand_low.contains("pro pack")
        || cand_low.contains("coin")
        || cand_low.contains("robux")
        || cand_low.contains("redkit")
}

fn search_steam_appid(name: &str) -> Option<String> {
    let full_tokens = tokenize(&clean_query(name));
    let mut best: Option<(f64, String)> = None;

    for term in query_variants(name) {
        let path = format!("/api/storesearch/?term={}&l=portuguese&cc=BR", url_encode(&term));
        let Some(body) = https_get("store.steampowered.com", &path) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else { continue };
        let Some(items) = v["items"].as_array() else { continue };

        let t_tokens = tokenize(&term);
        for item in items {
            if item["type"].as_str() != Some("app") {
                continue;
            }
            let Some(id) = item["id"].as_u64() else { continue };
            let Some(cand) = item["name"].as_str() else { continue };
            let cand_low = cand.to_lowercase();
            if is_dlc_or_pack(&cand_low) {
                continue;
            }
            let cand_tokens = tokenize(cand);
            let score = match_score(&full_tokens, &cand_tokens).max(match_score(&t_tokens, &cand_tokens) * 0.92);
            if score >= 0.65 && best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, id.to_string()));
            }
        }
        if best.as_ref().is_some_and(|b| b.0 >= 0.8) {
            break;
        }
    }
    best.map(|(_, id)| id)
}

fn search_steam_candidates(query: &str, limit: usize) -> Vec<MetadataCandidate> {
    let path = format!("/api/storesearch/?term={}&l=portuguese&cc=BR", url_encode(query));
    let Some(body) = https_get("store.steampowered.com", &path) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else {
        return Vec::new();
    };
    let Some(items) = v["items"].as_array() else {
        return Vec::new();
    };

    let mut targets: Vec<(String, String, Option<String>)> = Vec::new();
    for item in items {
        if targets.len() >= limit {
            break;
        }
        if item["type"].as_str() != Some("app") {
            continue;
        }
        let Some(id) = item["id"].as_u64() else { continue };
        let Some(name) = item["name"].as_str() else { continue };
        if is_dlc_or_pack(&name.to_lowercase()) {
            continue;
        }
        let tiny = item["tiny_image"].as_str().map(String::from);
        targets.push((id.to_string(), name.trim().to_string(), tiny));
    }

    // Busca detalhes de todos os candidatos Steam em paralelo (4x mais rápido)
    std::thread::scope(|s| {
        let handles: Vec<_> = targets
            .iter()
            .map(|(appid, name, tiny)| {
                s.spawn(move || {
                    if let Some(m) = fetch_steam_details(appid) {
                        Some(MetadataCandidate {
                            source: "Steam".into(),
                            title: name.clone(),
                            cover_url: m.cover_url.or_else(|| tiny.clone()),
                            hero_url: m.hero_url,
                            genres: m.genres,
                            developer: m.developer,
                            release_year: m.release_year,
                        })
                    } else {
                        tiny.clone().map(|img| MetadataCandidate {
                            source: "Steam".into(),
                            title: name.clone(),
                            cover_url: Some(img.clone()),
                            hero_url: Some(img),
                            genres: Vec::new(),
                            developer: None,
                            release_year: None,
                        })
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    })
}

// ---------- Xbox / Microsoft Store (DisplayCatalog — sem API key) ----------

fn norm_https(u: &str) -> String {
    let s = u.trim();
    if s.starts_with("//") {
        format!("https:{s}")
    } else {
        s.to_string()
    }
}

pub(crate) fn translate_genre(cat: &str) -> Option<String> {
    let low = cat.trim().to_lowercase();
    let mapped = match low.as_str() {
        "" | "other" | "outros" | "games" | "game" => return None,
        "action & adventure" => "Ação e Aventura",
        "action" => "Ação",
        "adventure" | "point-and-click" => "Aventura",
        "shooter" | "first-person shooter" | "fps" => "Tiro",
        "tactical" => "Tático",
        "racing & flying" | "racing" => "Corrida",
        "role playing" | "role-playing" | "role-playing (rpg)" | "rpg" => "RPG",
        "simulation" | "simulator" | "life simulation" | "vehicle simulation" => "Simulação",
        "strategy" | "real time strategy (rts)" | "turn-based strategy (tbs)" => "Estratégia",
        "sports" | "sport" => "Esportes",
        "fighting" => "Luta",
        "hack and slash/beat 'em up" | "hack and slash" => "Hack and Slash",
        "family & kids" => "Família",
        "platformer" | "platform" => "Plataforma",
        "puzzle & trivia" | "puzzle" => "Puzzle",
        "horror" => "Terror",
        "stealth" => "Furtividade",
        "sandbox" => "Mundo Aberto",
        "card & board" | "card & board game" => "Cartas e Tabuleiro",
        "classics" => "Clássicos",
        "multiplayer online battle arena" | "moba" => "MOBA",
        "indie" => "Indie",
        "arcade" => "Arcade",
        "music" => "Música",
        "visual novel" => "Visual Novel",
        _ => return Some(cat.trim().to_string()),
    };
    Some(mapped.to_string())
}

fn translate_xbox_category(cat: &str) -> Option<String> {
    translate_genre(cat)
}

fn clean_xbox_title(title: &str) -> String {
    let mut s = title.trim().to_string();
    for suffix in [" - Xbox", " for Windows", " (Windows)", " (PC)", " PC"] {
        if s.to_lowercase().ends_with(&suffix.to_lowercase()) && s.len() > suffix.len() + 2 {
            s.truncate(s.len() - suffix.len());
        }
    }
    s.trim().to_string()
}

fn search_xbox_ids(name: &str) -> Vec<(String, String, f64)> {
    let full_tokens = tokenize(&clean_query(name));
    let mut found: Vec<(String, String, f64)> = Vec::new();
    let mut seen = HashSet::new();

    for term in query_variants(name) {
        let path = format!(
            "/v7.0/productFamilies/autosuggest?market=BR&languages=pt-BR,en-US&query={}&productFamilyNames=Games",
            url_encode(&term)
        );
        let Some(body) = https_get("displaycatalog.mp.microsoft.com", &path) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else {
            continue;
        };
        let Some(results) = v["Results"].as_array() else { continue };
        let t_tokens = tokenize(&term);

        for group in results {
            let Some(prods) = group["Products"].as_array() else { continue };
            for p in prods {
                if p["Type"].as_str().is_some_and(|t| !t.eq_ignore_ascii_case("Game")) {
                    continue;
                }
                let Some(pid) = p["ProductId"].as_str() else { continue };
                let Some(raw_title) = p["Title"].as_str() else { continue };
                if !seen.insert(pid.to_string()) {
                    continue;
                }
                let title = clean_xbox_title(raw_title);
                if is_dlc_or_pack(&title.to_lowercase()) {
                    continue;
                }
                let cand_tokens = tokenize(&title);
                let score = match_score(&full_tokens, &cand_tokens).max(match_score(&t_tokens, &cand_tokens) * 0.92);
                found.push((pid.to_string(), title, score));
            }
        }
        if found.iter().any(|x| x.2 >= 0.85) {
            break;
        }
    }
    found.sort_by(|a, b| b.2.total_cmp(&a.2));
    found
}

fn parse_xbox_product(prod: &serde_json::Value) -> Option<(String, GameMetadata)> {
    let lp = prod["LocalizedProperties"].as_array()?.first()?;

    let title = lp["ProductTitle"]
        .as_str()
        .map(clean_xbox_title)
        .unwrap_or_default();

    let images = lp["Images"].as_array();
    let pick_image = |purposes: &[&str]| -> Option<String> {
        let arr = images?;
        for &purp in purposes {
            let best = arr
                .iter()
                .filter(|im| im["ImagePurpose"].as_str().is_some_and(|p| p.eq_ignore_ascii_case(purp)))
                .max_by_key(|im| im["Width"].as_u64().unwrap_or(0) * im["Height"].as_u64().unwrap_or(0));
            if let Some(uri) = best.and_then(|im| im["Uri"].as_str()).filter(|u| !u.is_empty()) {
                return Some(norm_https(uri));
            }
        }
        None
    };

    let cover_url = pick_image(&["Poster", "BrandedKeyArt", "BoxArt"]);
    let hero_url = pick_image(&["SuperHeroArt", "TitledHeroArt", "Hero", "Screenshot"]);
    // Tile quadrado oficial do dashboard Xbox (BoxArt 1:1 2160x2160), reduzido a 512px no CDN
    let square_url = images.and_then(|arr| {
        for purp in ["BoxArt", "FeaturePromotionalSquareArt"] {
            let found = arr.iter().find(|im| {
                let w = im["Width"].as_u64().unwrap_or(0);
                let h = im["Height"].as_u64().unwrap_or(0);
                im["ImagePurpose"].as_str().is_some_and(|p| p.eq_ignore_ascii_case(purp))
                    && w >= 300
                    && h > 0
                    && w.abs_diff(h) * 100 / h.max(1) <= 4
            });
            if let Some(uri) = found.and_then(|im| im["Uri"].as_str()).filter(|u| !u.is_empty()) {
                return Some(format!("{}?w=512&h=512&q=90", norm_https(uri)));
            }
        }
        None
    });

    let raw_dev = lp["DeveloperName"].as_str().unwrap_or("").trim();
    let raw_pub = lp["PublisherName"].as_str().unwrap_or("").trim();
    let dev_looks_bad = raw_dev.is_empty()
        || raw_dev.eq_ignore_ascii_case(&title)
        || raw_dev.to_lowercase().contains("- xbox");
    let developer = if !dev_looks_bad {
        Some(raw_dev.to_string())
    } else if !raw_pub.is_empty() {
        Some(raw_pub.to_string())
    } else {
        None
    };

    let mut genres: Vec<String> = Vec::new();
    let mut push_cat = |c: &str| {
        if let Some(tr) = translate_xbox_category(c) {
            if !genres.iter().any(|g| g.eq_ignore_ascii_case(&tr)) && genres.len() < 3 {
                genres.push(tr);
            }
        }
    };
    if let Some(cat) = prod["Properties"]["Category"].as_str() {
        push_cat(cat);
    }
    if let Some(cats) = prod["Properties"]["Categories"].as_array() {
        for c in cats {
            if let Some(s) = c.as_str() {
                push_cat(s);
            }
        }
    }

    let release_year = prod["MarketProperties"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|mp| mp["OriginalReleaseDate"].as_str())
        .and_then(extract_year);

    if cover_url.is_none() && developer.is_none() && genres.is_empty() {
        return None;
    }

    Some((
        title,
        GameMetadata {
            cover_url,
            hero_url,
            genres,
            developer,
            release_year,
            schema_v: CACHE_SCHEMA,
            source: Some("Xbox / Microsoft Store".into()),
            manual: false,
            square_url,
            square_checked: false,
        },
    ))
}

fn fetch_xbox_details(product_id: &str) -> Option<(String, GameMetadata)> {
    let path = format!("/v7.0/products?bigIds={product_id}&market=BR&languages=pt-BR,en-US");
    let body = https_get("displaycatalog.mp.microsoft.com", &path)?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let prod = v["Products"].as_array()?.first()?;
    parse_xbox_product(prod)
}

fn search_xbox_best(name: &str) -> Option<GameMetadata> {
    let ids = search_xbox_ids(name);
    for (pid, _, score) in ids.into_iter().take(3) {
        if score < 0.65 {
            break;
        }
        if let Some((_, m)) = fetch_xbox_details(&pid) {
            if m.cover_url.is_some() {
                return Some(m);
            }
        }
    }
    None
}

fn search_xbox_candidates(query: &str, limit: usize) -> Vec<MetadataCandidate> {
    let ids: Vec<(String, String, f64)> = search_xbox_ids(query).into_iter().take(limit).collect();
    if ids.is_empty() {
        return Vec::new();
    }
    // Consulta todos os ProductIds em uma única chamada em lote ao DisplayCatalog
    let big_ids: String = ids.iter().map(|(pid, _, _)| pid.as_str()).collect::<Vec<_>>().join(",");
    let path = format!("/v7.0/products?bigIds={big_ids}&market=BR&languages=pt-BR,en-US");
    let Some(body) = https_get("displaycatalog.mp.microsoft.com", &path) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else {
        return Vec::new();
    };
    let Some(prods) = v["Products"].as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for prod in prods {
        if let Some((title, m)) = parse_xbox_product(prod) {
            if title.is_empty() {
                continue;
            }
            out.push(MetadataCandidate {
                source: "Xbox".into(),
                title,
                cover_url: m.cover_url,
                hero_url: m.hero_url,
                genres: m.genres,
                developer: m.developer,
                release_year: m.release_year,
            });
        }
    }
    out
}

// ---------- GOG (detalhe por ID + busca por nome no catálogo) ----------

fn fetch_gog_details(gog_id: &str) -> Option<GameMetadata> {
    let body = https_get("api.gog.com", &format!("/v2/games/{gog_id}"))?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let cover_url = v["_links"]["boxArtImage"]["href"]
        .as_str()
        .or_else(|| v["_links"]["icon"]["href"].as_str())
        .map(norm_https);
    let hero_url = v["_links"]["backgroundImage"]["href"]
        .as_str()
        .or_else(|| v["_links"]["galaxyBackgroundImage"]["href"].as_str())
        .map(norm_https);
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
        source: Some("GOG".into()),
        manual: false,
        square_url: None,
        square_checked: false,
    })
}

fn parse_gog_catalog_product(p: &serde_json::Value) -> Option<(String, GameMetadata)> {
    let title = p["title"].as_str()?.trim().to_string();
    let cover_url = p["coverVertical"]
        .as_str()
        .or_else(|| p["coverHorizontal"].as_str())
        .filter(|s| !s.is_empty())
        .map(norm_https);
    let hero_url = p["galaxyBackgroundImage"]
        .as_str()
        .or_else(|| p["coverHorizontal"].as_str())
        .filter(|s| !s.is_empty())
        .map(norm_https);
    let developer = p["developers"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|d| d.as_str())
        .map(String::from);
    let genres: Vec<String> = p["genres"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x["name"].as_str().map(String::from))
                .take(3)
                .collect()
        })
        .unwrap_or_default();
    let release_year = p["releaseDate"]
        .as_str()
        .or_else(|| p["storeReleaseDate"].as_str())
        .and_then(extract_year);

    Some((
        title,
        GameMetadata {
            cover_url,
            hero_url,
            genres,
            developer,
            release_year,
            schema_v: CACHE_SCHEMA,
            source: Some("GOG".into()),
            manual: false,
            square_url: None,
            square_checked: false,
        },
    ))
}

fn search_gog_best(name: &str) -> Option<GameMetadata> {
    let full_tokens = tokenize(&clean_query(name));
    let mut best: Option<(f64, GameMetadata)> = None;
    for term in query_variants(name) {
        let path = format!("/v1/catalog?limit=8&query=like%3A{}&productType=in%3Agame", url_encode(&term));
        let Some(body) = https_get("catalog.gog.com", &path) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else { continue };
        let Some(products) = v["products"].as_array() else { continue };
        for p in products {
            let Some((title, m)) = parse_gog_catalog_product(p) else { continue };
            if is_dlc_or_pack(&title.to_lowercase()) {
                continue;
            }
            let score = match_score(&full_tokens, &tokenize(&title));
            if score >= 0.7 && best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, m));
            }
        }
        if best.is_some() {
            break;
        }
    }
    best.map(|(_, m)| m)
}

fn search_gog_candidates(query: &str, limit: usize) -> Vec<MetadataCandidate> {
    let path = format!("/v1/catalog?limit=8&query=like%3A{}&productType=in%3Agame", url_encode(query));
    let Some(body) = https_get("catalog.gog.com", &path) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else {
        return Vec::new();
    };
    let Some(products) = v["products"].as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for p in products {
        if out.len() >= limit {
            break;
        }
        let Some((title, m)) = parse_gog_catalog_product(p) else { continue };
        if is_dlc_or_pack(&title.to_lowercase()) {
            continue;
        }
        out.push(MetadataCandidate {
            source: "GOG".into(),
            title,
            cover_url: m.cover_url,
            hero_url: m.hero_url,
            genres: m.genres,
            developer: m.developer,
            release_year: m.release_year,
        });
    }
    out
}

// ---------- LaunchBox Games Database (sem chave, ideal para PC, consoles e emuladores) ----------

#[derive(Debug, Clone)]
struct LaunchBoxCard {
    detail_path: String,
    title: String,
    platform: String,
    cover_url: Option<String>,
    hero_url: Option<String>,
    release_year: Option<String>,
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&#x2F;", "/")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .trim()
        .to_string()
}

fn norm_launchbox_img(raw: &str) -> Option<String> {
    let cleaned = raw
        .trim()
        .trim_end_matches("&quot;")
        .trim_end_matches(");")
        .trim_end_matches('"')
        .trim_end_matches('\'')
        .replace("launchbox-app.com//", "launchbox-app.com/");
    if cleaned.starts_with("https://")
        && cleaned.contains("launchbox-app.com/")
        && (cleaned.ends_with(".jpg")
            || cleaned.ends_with(".jpeg")
            || cleaned.ends_with(".png")
            || cleaned.ends_with(".webp"))
    {
        Some(cleaned)
    } else {
        None
    }
}

fn extract_attr<'a>(s: &'a str, needle: &str) -> Option<&'a str> {
    let i = s.find(needle)?;
    let rest = &s[i + needle.len()..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn extract_tag_text(s: &str, open_prefix: &str, close_tag: &str) -> Option<String> {
    let i = s.find(open_prefix)?;
    let rest = &s[i + open_prefix.len()..];
    let gt = rest.find('>')?;
    let after = &rest[gt + 1..];
    let end = after.find(close_tag)?;
    let text = decode_html_entities(&after[..end]);
    (!text.is_empty()).then_some(text)
}

fn parse_launchbox_search_cards(html: &str) -> Vec<LaunchBoxCard> {
    let mut out = Vec::new();
    for chunk in html.split("class=\"games-grid-card").skip(1) {
        let Some(detail_path) = extract_attr(chunk, "href=\"/games/details/")
            .map(|p| format!("/games/details/{p}"))
        else {
            continue;
        };

        let img_part = chunk
            .find("class=\"cardContent\"")
            .map(|i| &chunk[..i])
            .unwrap_or(chunk);
        let (before_over, after_over) = match img_part.find("class=\"imgOver\"") {
            Some(i) => (&img_part[..i], Some(&img_part[i..])),
            None => (img_part, None),
        };
        let hero_url = extract_attr(before_over, "src=\"").and_then(norm_launchbox_img);
        let cover_url = after_over
            .and_then(|s| extract_attr(s, "src=\""))
            .and_then(norm_launchbox_img)
            .or_else(|| hero_url.clone());

        let content = chunk
            .find("class=\"cardTitle\"")
            .map(|i| &chunk[i..])
            .unwrap_or(chunk);
        let Some(title) = extract_tag_text(content, "<h3", "</h3>") else {
            continue;
        };
        let after_h3 = content
            .find("</h3>")
            .map(|i| &content[i + 5..])
            .unwrap_or("");
        let platform = extract_tag_text(after_h3, "<p", "</p>").unwrap_or_default();
        let release_year = chunk
            .find("Released")
            .and_then(|i| extract_year(&chunk[i..(i + 260).min(chunk.len())]));

        out.push(LaunchBoxCard {
            detail_path,
            title,
            platform,
            cover_url,
            hero_url,
            release_year,
        });
    }
    out
}

fn parse_dimensions(s: &str) -> Option<(u32, u32)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i + 5 < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start_w = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let w_str = &s[start_w..i];
            let mut j = i;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if j < bytes.len() && (bytes[j] == b'x' || bytes[j] == b'X') {
                j += 1;
                while j < bytes.len() && bytes[j] == b' ' {
                    j += 1;
                }
                let start_h = j;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if j > start_h {
                    if let (Ok(w), Ok(h)) = (w_str.parse::<u32>(), s[start_h..j].parse::<u32>()) {
                        if (50..=10000).contains(&w) && (50..=10000).contains(&h) {
                            return Some((w, h));
                        }
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

fn pick_launchbox_section_image(html: &str, heading: &str, min_width: u32, prefer_landscape: bool) -> Option<String> {
    let (idx, adv) = html
        .find(&format!(">{heading}<"))
        .map(|i| (i, heading.len() + 2))
        .or_else(|| html.find(&format!("> {heading} <")).map(|i| (i, heading.len() + 4)))?;
    let rest = &html[idx + adv..];
    let end = rest
        .find("<h3")
        .or_else(|| rest.find("<h2"))
        .unwrap_or(rest.len())
        .min(35_000);
    let section = &rest[..end];

    let mut fallback: Option<String> = None;
    let mut cursor = section;
    while let Some(pos) = cursor.find("src=\"https://") {
        let after = &cursor[pos + 5..];
        let Some(q) = after.find('"') else { break };
        let url_raw = &after[..q];
        let tail_end = (q + 450).min(after.len());
        let tail = &after[q..tail_end];
        if let Some(url) = norm_launchbox_img(url_raw) {
            if fallback.is_none() {
                fallback = Some(url.clone());
            }
            if let Some((w, h)) = parse_dimensions(tail) {
                let orient_ok = if prefer_landscape { w >= h } else { h >= w };
                if w >= min_width && orient_ok {
                    return Some(url);
                }
            }
        }
        cursor = &after[q + 1..];
    }
    fallback
}

fn extract_launchbox_dd_links(html: &str, label: &str) -> Vec<String> {
    let Some(idx) = html
        .find(&format!(" {label} </dt>"))
        .or_else(|| html.find(&format!(">{label}</dt>")))
    else {
        return Vec::new();
    };
    let rest = &html[idx..];
    let Some(dd_end) = rest.find("</dd>") else {
        return Vec::new();
    };
    let dd = &rest[..dd_end];
    let mut out = Vec::new();
    let mut cur = dd;
    while let Some(a_pos) = cur.find("<a ") {
        let after_a = &cur[a_pos + 3..];
        let Some(gt) = after_a.find('>') else { break };
        let body = &after_a[gt + 1..];
        let Some(close) = body.find("</a>") else { break };
        let text = decode_html_entities(&body[..close]);
        if !text.is_empty() && !out.contains(&text) {
            out.push(text);
        }
        cur = &body[close + 4..];
    }
    out
}

fn parse_launchbox_detail(
    html: &str,
    fallback_cover: Option<String>,
    fallback_hero: Option<String>,
    fallback_year: Option<String>,
) -> GameMetadata {
    let cover_url = pick_launchbox_section_image(html, "Box - Front", 400, false)
        .or_else(|| pick_launchbox_section_image(html, "Fanart - Box - Front", 400, false))
        .or(fallback_cover);

    let hero_bg = html.find("bg-hero-overlay").and_then(|i| {
        let slice = &html[i..(i + 500).min(html.len())];
        let u = slice.find("https://")?;
        let rest = &slice[u..];
        let end = rest.find(|c| matches!(c, '&' | '"' | '\'' | ')'))?;
        norm_launchbox_img(&rest[..end])
    });

    let hero_url = pick_launchbox_section_image(html, "Fanart - Background", 1000, true)
        .or(hero_bg)
        .or(fallback_hero)
        .or_else(|| cover_url.clone());

    let developer = extract_launchbox_dd_links(html, "Developers")
        .into_iter()
        .next()
        .or_else(|| extract_launchbox_dd_links(html, "Publishers").into_iter().next());

    let release_year = html
        .find("Release Date")
        .and_then(|i| extract_year(&html[i..(i + 320).min(html.len())]))
        .or(fallback_year);

    let genres = extract_launchbox_dd_links(html, "Genre")
        .into_iter()
        .filter_map(|g| translate_xbox_category(&g))
        .take(3)
        .collect();

    GameMetadata {
        cover_url,
        hero_url,
        genres,
        developer,
        release_year,
        source: Some("LaunchBox".into()),
        schema_v: CACHE_SCHEMA,
        manual: false,
        square_url: None,
        square_checked: false,
    }
}

fn launchbox_platform_bonus(platform: &str) -> f64 {
    let p = platform.to_lowercase();
    if p.contains("windows") || p.contains("pc") {
        0.04
    } else if p.contains("switch") || p.contains("wii u") || p.contains("playstation 5") || p.contains("xbox series") {
        0.03
    } else if p.contains("playstation") || p.contains("xbox") || p.contains("nintendo") {
        0.02
    } else {
        0.0
    }
}

fn fetch_launchbox_detail(card: &LaunchBoxCard) -> GameMetadata {
    if let Some(html) = https_get("gamesdb.launchbox-app.com", &card.detail_path) {
        return parse_launchbox_detail(
            &html,
            card.cover_url.clone(),
            card.hero_url.clone(),
            card.release_year.clone(),
        );
    }
    GameMetadata {
        cover_url: card.cover_url.clone(),
        hero_url: card.hero_url.clone().or_else(|| card.cover_url.clone()),
        genres: Vec::new(),
        developer: None,
        release_year: card.release_year.clone(),
        source: Some("LaunchBox".into()),
        schema_v: CACHE_SCHEMA,
        manual: false,
        square_url: None,
        square_checked: false,
    }
}

fn search_launchbox_best(name: &str) -> Option<GameMetadata> {
    let cleaned = clean_query(name);
    if cleaned.len() < 2 {
        return None;
    }
    let path = format!("/games/results/{}", url_encode(&cleaned));
    let html = https_get("gamesdb.launchbox-app.com", &path)?;
    let cards = parse_launchbox_search_cards(&html);
    let q_tokens = tokenize(&cleaned);

    let best = cards
        .into_iter()
        .filter_map(|c| {
            let base = match_score(&q_tokens, &tokenize(&c.title));
            if base < 0.65 {
                return None;
            }
            let bonus = launchbox_platform_bonus(&c.platform)
                + if c.cover_url.is_some() { 0.02 } else { 0.0 };
            Some((base + bonus, c))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))?
        .1;

    Some(fetch_launchbox_detail(&best))
}

fn search_launchbox_candidates(query: &str, limit: usize) -> Vec<MetadataCandidate> {
    let path = format!("/games/results/{}", url_encode(query));
    let Some(html) = https_get("gamesdb.launchbox-app.com", &path) else {
        return Vec::new();
    };
    let q_tokens = tokenize(query);
    let mut ranked: Vec<(f64, LaunchBoxCard)> = parse_launchbox_search_cards(&html)
        .into_iter()
        .map(|c| {
            let s = match_score(&q_tokens, &tokenize(&c.title))
                + launchbox_platform_bonus(&c.platform)
                + if c.cover_url.is_some() { 0.05 } else { 0.0 };
            (s, c)
        })
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut seen_titles = HashSet::new();
    let mut picked: Vec<LaunchBoxCard> = Vec::new();
    for (_, card) in ranked {
        if seen_titles.insert(card.title.to_lowercase()) {
            picked.push(card);
            if picked.len() >= limit {
                break;
            }
        }
    }

    std::thread::scope(|s| {
        let handles: Vec<_> = picked
            .into_iter()
            .enumerate()
            .map(|(idx, card)| {
                s.spawn(move || {
                    let meta = if idx < 3 {
                        fetch_launchbox_detail(&card)
                    } else {
                        GameMetadata {
                            cover_url: card.cover_url.clone(),
                            hero_url: card.hero_url.clone().or_else(|| card.cover_url.clone()),
                            genres: Vec::new(),
                            developer: None,
                            release_year: card.release_year.clone(),
                            source: Some("LaunchBox".into()),
                            schema_v: CACHE_SCHEMA,
                            manual: false,
                            square_url: None,
                            square_checked: false,
                        }
                    };
                    let title = if card.platform.is_empty() {
                        card.title
                    } else {
                        format!("{} ({})", card.title, card.platform)
                    };
                    MetadataCandidate {
                        source: "LaunchBox".into(),
                        title,
                        cover_url: meta.cover_url,
                        hero_url: meta.hero_url,
                        genres: meta.genres,
                        developer: meta.developer,
                        release_year: meta.release_year,
                    }
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    })
}

// ---------- CheapShark (ponte cross-store gratuita) ----------

fn search_cheapshark_best(name: &str, allow_steam: bool) -> Option<GameMetadata> {
    let cleaned = clean_query(name);
    if cleaned.len() < 2 {
        return None;
    }
    let path = format!("/api/1.0/games?title={}&limit=6", url_encode(&cleaned));
    let body = https_get("www.cheapshark.com", &path)?;
    let arr = serde_json::from_str::<serde_json::Value>(&body).ok()?.as_array()?.clone();
    let q_tokens = tokenize(&cleaned);

    let mut best: Option<(f64, Option<String>, Option<String>)> = None;
    for item in arr {
        let Some(title) = item["external"].as_str() else { continue };
        if is_dlc_or_pack(&title.to_lowercase()) {
            continue;
        }
        let score = match_score(&q_tokens, &tokenize(title));
        if score >= 0.7 && best.as_ref().is_none_or(|b| score > b.0) {
            let steam_id = item["steamAppID"].as_str().filter(|s| !s.is_empty()).map(String::from);
            let thumb = item["thumb"].as_str().filter(|s| s.starts_with("https://")).map(String::from);
            best = Some((score, steam_id, thumb));
        }
    }
    let (_, steam_id, thumb) = best?;
    if allow_steam {
        if let Some(appid) = steam_id {
            if let Some(m) = fetch_steam_details(&appid) {
                return Some(m);
            }
        }
    }
    thumb.map(|t| GameMetadata {
        cover_url: Some(t.clone()),
        hero_url: Some(t),
        genres: Vec::new(),
        developer: None,
        release_year: None,
        schema_v: CACHE_SCHEMA,
        source: Some("CheapShark".into()),
        manual: false,
        square_url: None,
        square_checked: false,
    })
}

// ---------- Tiles quadrados 1:1 de console (Xbox, PlayStation, Nintendo, SteamGridDB) ----------

/// Converte URLs pesadas do CDN PlayStation (PNG 1024px ~1,5 MB) para o redimensionador oficial (JPEG 512px ~70 KB).
fn ps_resized(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("https://vulcan.dl.playstation.net/") {
        return format!("https://image.api.playstation.com/vulcan/{rest}?w=512");
    }
    if let Some(rest) = url.strip_prefix("https://apollo2.dl.playstation.net/cdn/") {
        return format!("https://image.api.playstation.com/cdn/{rest}?w=512");
    }
    url.to_string()
}

fn clean_store_title(s: &str) -> String {
    let mut t = s.replace('™', "").replace('®', "");
    for suf in [" PS4 & PS5", " PS4 e PS5", " PS5 & PS4", " PS4", " PS5", " para PS4", " para PS5"] {
        if let Some(i) = t.find(suf) {
            t.truncate(i);
        }
    }
    t.trim().to_string()
}

/// PlayStation Store (Chihiro, público e sem chave): tipo 10 = tile 1:1 1024px e tipo 12 = hero 1920x1080.
fn parse_playstation_chihiro(body: &str, name: &str) -> Option<(String, Option<String>)> {
    let cleaned = clean_query(name);
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let q_tokens = tokenize(&cleaned);
    let mut best: Option<(f64, String, Option<String>)> = None;
    for link in v["links"].as_array()? {
        let Some(title) = link["name"].as_str() else { continue };
        let title = clean_store_title(title);
        let low = title.to_lowercase();
        if is_dlc_or_pack(&low) || low.contains("bundle") || low.contains("conjunto") {
            continue;
        }
        let full_game = link["game_contentType"]
            .as_str()
            .is_some_and(|c| c.contains("completo") || c.eq_ignore_ascii_case("full game"));
        let score = match_score(&q_tokens, &tokenize(&title)) + if full_game { 0.04 } else { 0.0 };
        if score < 0.8 {
            continue;
        }
        let imgs = link["images"].as_array();
        let sq = imgs.and_then(|arr| {
            arr.iter()
                .find(|im| im["type"].as_u64() == Some(10))
                .and_then(|im| im["url"].as_str())
                .filter(|u| u.starts_with("https://"))
                .map(ps_resized)
        });
        let hero = imgs.and_then(|arr| {
            arr.iter()
                .find(|im| im["type"].as_u64() == Some(12))
                .and_then(|im| im["url"].as_str())
                .filter(|u| u.starts_with("https://"))
                .map(String::from)
        });
        if let Some(url) = sq {
            if best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, url, hero));
            }
        }
    }
    best.map(|(_, sq, hr)| (sq, hr))
}

fn search_playstation_art(name: &str) -> Option<(String, Option<String>)> {
    let cleaned = clean_query(name);
    if cleaned.len() < 2 {
        return None;
    }
    let path = format!(
        "/store/api/chihiro/00_09_000/tumbler/BR/pt/999/{}?suggested_size=8&mode=game",
        url_encode(&cleaned)
    );
    let body = https_get("store.playstation.com", &path)?;
    parse_playstation_chihiro(&body, name)
}

/// Nintendo eShop Europa (Solr público e sem chave): `image_url_sq_s` = tile 1:1 500x500 e `image_url_h2x1_s` = hero 2:1.
fn parse_nintendo_eshop(body: &str, name: &str) -> Option<(String, Option<String>)> {
    let cleaned = clean_query(name);
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let q_tokens = tokenize(&cleaned);
    let mut best: Option<(f64, String, Option<String>)> = None;
    for doc in v["response"]["docs"].as_array()? {
        let Some(title) = doc["title"].as_str() else { continue };
        let score = match_score(&q_tokens, &tokenize(&clean_store_title(title)));
        if score < 0.8 {
            continue;
        }
        let Some(img) = doc["image_url_sq_s"].as_str().filter(|u| !u.is_empty()) else { continue };
        let url = norm_https(img);
        let hero = doc["image_url_h2x1_s"]
            .as_str()
            .filter(|u| !u.is_empty())
            .map(norm_https);
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, url, hero));
        }
    }
    best.map(|(_, sq, hr)| (sq, hr))
}

fn search_nintendo_art(name: &str) -> Option<(String, Option<String>)> {
    let cleaned = clean_query(name);
    if cleaned.len() < 2 {
        return None;
    }
    let path = format!(
        "/en/select?q={}&fq=type:GAME&rows=8&wt=json&fl=title,image_url_sq_s,image_url_h2x1_s",
        url_encode(&cleaned)
    );
    let body = https_get("search.nintendo-europe.com", &path)?;
    parse_nintendo_eshop(&body, name)
}

/// SteamGridDB (opcional com chave): grids quadradas 512x512 / 1024x1024 feitas para dashboards de console.
fn search_steamgriddb_square(name: &str, api_key: &str) -> Option<String> {
    let cleaned = clean_query(name);
    if cleaned.len() < 2 {
        return None;
    }
    let auth = format!("Authorization: Bearer {api_key}\r\n");
    let body = https_get_auth(
        "www.steamgriddb.com",
        &format!("/api/v2/search/autocomplete/{}", url_encode(&cleaned)),
        &auth,
    )?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let q_tokens = tokenize(&cleaned);
    let gid = v["data"]
        .as_array()?
        .iter()
        .filter_map(|item| {
            let id = item["id"].as_u64()?;
            let title = item["name"].as_str()?;
            let s = match_score(&q_tokens, &tokenize(title));
            (s >= 0.75).then_some((s, id))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))?
        .1;
    https_get_auth(
        "www.steamgriddb.com",
        &format!("/api/v2/grids/game/{gid}?dimensions=512x512,1024x1024&limit=1"),
        &auth,
    )
    .and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok())
    .and_then(|v| v["data"].as_array()?.first()?.get("url")?.as_str().map(String::from))
}

fn launcher_is_nintendo(launcher: &str) -> bool {
    let l = launcher.to_lowercase();
    ["switch", "wii", "cemu", "yuzu", "ryujinx", "eden", "citron", "sudachi", "dolphin", "gc/"]
        .iter()
        .any(|k| l.contains(k))
}

fn launcher_is_playstation(launcher: &str) -> bool {
    let l = launcher.to_lowercase();
    l.starts_with("ps") || ["rpcs3", "shadps4", "pcsx2", "ppsspp", "duckstation"].iter().any(|k| l.contains(k))
}

/// Busca o tile quadrado 1:1 oficial (e hero quando disponível) em cascata, priorizando a plataforma de origem.
pub(crate) fn fetch_console_art(g: &Game, cfg: &MetadataSourcesConfig) -> (Option<String>, Option<String>) {
    let name = if g.id.starts_with("minecraft:") { "Minecraft" } else { g.name.as_str() };
    let sgdb_key = cfg.steamgriddb_key.trim().to_string();
    let xbox = || -> Option<(String, Option<String>)> {
        if !cfg.xbox {
            return None;
        }
        search_xbox_ids(name)
            .into_iter()
            .take(2)
            .filter(|(_, _, s)| *s >= 0.8)
            .find_map(|(pid, _, _)| {
                let (_, m) = fetch_xbox_details(&pid)?;
                m.square_url.map(|sq| (sq, m.hero_url))
            })
    };
    let ps = || search_playstation_art(name);
    let nin = || search_nintendo_art(name);
    let sgdb = || {
        (!sgdb_key.is_empty())
            .then(|| search_steamgriddb_square(name, &sgdb_key))
            .flatten()
            .map(|sq| (sq, None))
    };

    let found = if launcher_is_nintendo(&g.launcher) {
        nin().or_else(sgdb).or_else(xbox)
    } else if launcher_is_playstation(&g.launcher) {
        ps().or_else(sgdb).or_else(xbox)
    } else {
        xbox().or_else(ps).or_else(sgdb).or_else(nin)
    };
    match found {
        Some((sq, hr)) => {
            logger::info("METADATA", format!("tile quadrado 1:1 de {} -> {}", g.name, sq));
            (Some(sq), hr)
        }
        None => (None, None),
    }
}

// ---------- SteamGridDB (opcional com chave gratuita do usuário) ----------

fn fetch_steamgriddb_art(game_id: u64, api_key: &str) -> (Option<String>, Option<String>) {
    let auth = format!("Authorization: Bearer {api_key}\r\n");
    let cover = https_get_auth(
        "www.steamgriddb.com",
        &format!("/api/v2/grids/game/{game_id}?dimensions=600x900&limit=1"),
        &auth,
    )
    .and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok())
    .and_then(|v| v["data"].as_array()?.first()?.get("url")?.as_str().map(String::from));

    let hero = https_get_auth(
        "www.steamgriddb.com",
        &format!("/api/v2/heroes/game/{game_id}?limit=1"),
        &auth,
    )
    .and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok())
    .and_then(|v| v["data"].as_array()?.first()?.get("url")?.as_str().map(String::from));

    (cover, hero)
}

pub(crate) fn epoch_to_year(ts: i64) -> Option<String> {
    if ts <= 0 {
        return None;
    }
    chrono::DateTime::from_timestamp(ts, 0).map(|dt| dt.format("%Y").to_string())
}

fn search_steamgriddb_best(name: &str, api_key: &str) -> Option<GameMetadata> {
    let cleaned = clean_query(name);
    if cleaned.len() < 2 {
        return None;
    }
    let auth = format!("Authorization: Bearer {api_key}\r\n");
    let body = https_get_auth(
        "www.steamgriddb.com",
        &format!("/api/v2/search/autocomplete/{}", url_encode(&cleaned)),
        &auth,
    )?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let items = v["data"].as_array()?;
    let q_tokens = tokenize(&cleaned);

    let mut best: Option<(f64, u64, Option<String>)> = None;
    for item in items {
        let Some(id) = item["id"].as_u64() else { continue };
        let Some(title) = item["name"].as_str() else { continue };
        let score = match_score(&q_tokens, &tokenize(title));
        if score >= 0.65 && best.as_ref().is_none_or(|b| score > b.0) {
            let year = item["release_date"].as_i64().and_then(epoch_to_year);
            best = Some((score, id, year));
        }
    }
    let (_, gid, release_year) = best?;
    let (cover_url, hero_url) = fetch_steamgriddb_art(gid, api_key);
    if cover_url.is_none() && hero_url.is_none() {
        return None;
    }
    Some(GameMetadata {
        cover_url,
        hero_url,
        genres: Vec::new(),
        developer: None,
        release_year,
        schema_v: CACHE_SCHEMA,
        source: Some("SteamGridDB".into()),
        manual: false,
        square_url: None,
        square_checked: false,
    })
}

fn search_steamgriddb_candidates(query: &str, api_key: &str, limit: usize) -> Vec<MetadataCandidate> {
    let auth = format!("Authorization: Bearer {api_key}\r\n");
    let Some(body) = https_get_auth(
        "www.steamgriddb.com",
        &format!("/api/v2/search/autocomplete/{}", url_encode(query)),
        &auth,
    ) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else {
        return Vec::new();
    };
    let Some(items) = v["data"].as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items.iter().take(limit) {
        let Some(id) = item["id"].as_u64() else { continue };
        let Some(title) = item["name"].as_str() else { continue };
        let year = item["release_date"].as_i64().and_then(epoch_to_year);
        let (cover_url, hero_url) = fetch_steamgriddb_art(id, api_key);
        out.push(MetadataCandidate {
            source: "SteamGridDB".into(),
            title: title.trim().to_string(),
            cover_url,
            hero_url,
            genres: Vec::new(),
            developer: None,
            release_year: year,
        });
    }
    out
}

// ---------- RAWG.io (opcional com chave gratuita do usuário) ----------

fn fetch_rawg_developer(id: u64, api_key: &str) -> Option<String> {
    let body = https_get("api.rawg.io", &format!("/api/games/{id}?key={}", url_encode(api_key)))?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    v["developers"]
        .as_array()?
        .first()?
        .get("name")?
        .as_str()
        .map(String::from)
}

fn parse_rawg_item(item: &serde_json::Value, api_key: &str) -> Option<(String, GameMetadata)> {
    let id = item["id"].as_u64()?;
    let title = item["name"].as_str()?.trim().to_string();
    let bg = item["background_image"].as_str().filter(|s| !s.is_empty()).map(String::from);
    let genres: Vec<String> = item["genres"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|g| g["name"].as_str().map(String::from))
                .take(3)
                .collect()
        })
        .unwrap_or_default();
    let release_year = item["released"].as_str().and_then(extract_year);
    let developer = fetch_rawg_developer(id, api_key);
    Some((
        title,
        GameMetadata {
            cover_url: bg.clone(),
            hero_url: bg,
            genres,
            developer,
            release_year,
            schema_v: CACHE_SCHEMA,
            source: Some("RAWG".into()),
            manual: false,
            square_url: None,
            square_checked: false,
        },
    ))
}

fn search_rawg_best(name: &str, api_key: &str) -> Option<GameMetadata> {
    let cleaned = clean_query(name);
    if cleaned.len() < 2 {
        return None;
    }
    let path = format!("/api/games?key={}&search={}&page_size=5", url_encode(api_key), url_encode(&cleaned));
    let body = https_get("api.rawg.io", &path)?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let results = v["results"].as_array()?;
    let q_tokens = tokenize(&cleaned);

    let mut best: Option<(f64, &serde_json::Value)> = None;
    for item in results {
        let Some(title) = item["name"].as_str() else { continue };
        let score = match_score(&q_tokens, &tokenize(title));
        if score >= 0.65 && best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, item));
        }
    }
    let (_, item) = best?;
    parse_rawg_item(item, api_key).map(|(_, m)| m)
}

fn search_rawg_candidates(query: &str, api_key: &str, limit: usize) -> Vec<MetadataCandidate> {
    let path = format!("/api/games?key={}&search={}&page_size={limit}", url_encode(api_key), url_encode(query));
    let Some(body) = https_get("api.rawg.io", &path) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) else {
        return Vec::new();
    };
    let Some(results) = v["results"].as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in results.iter().take(limit) {
        if let Some((title, m)) = parse_rawg_item(item, api_key) {
            out.push(MetadataCandidate {
                source: "RAWG".into(),
                title,
                cover_url: m.cover_url,
                hero_url: m.hero_url,
                genres: m.genres,
                developer: m.developer,
                release_year: m.release_year,
            });
        }
    }
    out
}

// ---------- Normalização e similaridade ----------

fn clean_query(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.eq_ignore_ascii_case("zelda on pc") || trimmed.eq_ignore_ascii_case("zeldaonpc") {
        return "The Legend of Zelda Breath of the Wild".to_string();
    }
    let mut s = trimmed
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

/// Pontuação que preserva precisão entre sequências (ex.: Division vs Division 2),
/// mas aceita renomeações sutis como "Asphalt Legends Unite" ↔ "Asphalt Legends".
fn match_score(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    let dice = similarity(a, b);
    if dice >= 0.65 {
        return dice;
    }
    let common = a.intersection(b).count();
    let min_len = a.len().min(b.len());
    // Ex.: "Asphalt Legends Unite" (3) vs "Asphalt Legends" (2) -> 2/2 = 1.0, mas bloqueia "XIII" (1) vs "Final Fantasy XIII"
    if common >= 2 && common == min_len && (a.len().abs_diff(b.len()) <= 1) {
        return 0.78;
    }
    dice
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
const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn https_request(
    host: &str,
    path: &str,
    verb: &str,
    read_body: bool,
    extra_headers: Option<&str>,
) -> Option<(u32, u32, String)> {
    let agent = wide("VONRYX/0.3");
    let host_w = wide(host);
    let path_w = wide(path);
    let verb_w = wide(verb);
    let hdr_w = extra_headers.map(wide);
    let (hdr_ptr, hdr_len) = match &hdr_w {
        Some(w) => (w.as_ptr(), (w.len().saturating_sub(1)) as u32),
        None => (std::ptr::null(), 0),
    };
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
        WinHttpSetTimeouts(session, 3000, 3000, 3000, 5000);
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
        let sent = WinHttpSendRequest(req, hdr_ptr, hdr_len, std::ptr::null_mut(), 0, 0, 0) != 0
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

pub(crate) fn https_get(host: &str, path: &str) -> Option<String> {
    let (status, _, body) = https_request(host, path, "GET", true, None)?;
    (status == 200).then_some(body)
}

fn https_get_auth(host: &str, path: &str, headers: &str) -> Option<String> {
    let (status, _, body) = https_request(host, path, "GET", true, Some(headers))?;
    (status == 200).then_some(body)
}

/// Garante que a imagem existe (200 OK) e não é o placeholder cinza de ~1,6 KB da Steam.
fn https_head_valid_image(host: &str, path: &str) -> bool {
    https_request(host, path, "HEAD", false, None).is_some_and(|(s, len, _)| s == 200 && len >= 5000)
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
        assert!(match_score(&tokenize("XIII"), &tokenize("FINAL FANTASY XIII")) < 0.65);
        assert!(match_score(&tokenize("Asphalt Legends Unite"), &tokenize("Asphalt Legends")) >= 0.75);
    }

    #[test]
    fn extracts_release_year() {
        assert_eq!(extract_year("10 out. 2025"), Some("2025".into()));
        assert_eq!(extract_year("2020-11-10T00:00:00+01:00"), Some("2020".into()));
    }

    #[test]
    fn cleans_xbox_titles_and_translates_categories() {
        assert_eq!(clean_xbox_title("Roblox - Xbox"), "Roblox");
        assert_eq!(clean_xbox_title("Minecraft for Windows"), "Minecraft");
        assert_eq!(translate_xbox_category("Action & adventure").as_deref(), Some("Ação e Aventura"));
        assert_eq!(translate_xbox_category("Role-Playing").as_deref(), Some("RPG"));
        assert_eq!(translate_xbox_category("Other"), None);
    }

    #[test]
    fn parses_launchbox_search_and_detail_html() {
        assert_eq!(clean_query("Zelda on PC"), "The Legend of Zelda Breath of the Wild");

        let search_html = r#"
            <div class="games-grid-card col-xl-3">
              <a href="/games/details/73994-the-legend-of-zelda-breath-of-the-wild">
                <div class="cardImgPart">
                  <img src="https://images.launchbox-app.com/hero.jpg" />
                  <div class="imgOver">
                    <img src="https://images.launchbox-app.com/box.jpg" />
                  </div>
                </div>
                <div class="cardContent">
                  <div class="cardTitle">
                    <h3>The Legend of Zelda: Breath of the Wild</h3>
                    <p>Nintendo Wii U</p>
                  </div>
                  <div>Released March 3, 2017</div>
                </div>
              </a>
            </div>
        "#;
        let cards = parse_launchbox_search_cards(search_html);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].title, "The Legend of Zelda: Breath of the Wild");
        assert_eq!(cards[0].platform, "Nintendo Wii U");
        assert_eq!(cards[0].cover_url.as_deref(), Some("https://images.launchbox-app.com/box.jpg"));
        assert_eq!(cards[0].hero_url.as_deref(), Some("https://images.launchbox-app.com/hero.jpg"));
        assert_eq!(cards[0].release_year.as_deref(), Some("2017"));

        let detail_html = r#"
            <dt> Developers </dt><dd><span><a href="/dev/3">Nintendo</a></span></dd>
            <dt> Release Date </dt><dd><time datetime="March 03, 2017">March 03, 2017</time></dd>
            <dt> Genre </dt><dd><a href="/g/1">Action</a><a href="/g/2">Adventure</a></dd>
            <h3>Box - Front</h3>
            <div><img src="https://images.launchbox-app.com//small.jpg"><span>199 x 281</span></div>
            <div><img src="https://images.launchbox-app.com//hdbox.jpg"><span>1532 x 2156</span></div>
            <h3>Fanart - Background</h3>
            <div><img src="https://images.launchbox-app.com//bg4k.jpg"><span>3840 x 2160</span></div>
        "#;
        let meta = parse_launchbox_detail(detail_html, None, None, None);
        assert_eq!(meta.source.as_deref(), Some("LaunchBox"));
        assert_eq!(meta.developer.as_deref(), Some("Nintendo"));
        assert_eq!(meta.release_year.as_deref(), Some("2017"));
        assert_eq!(meta.genres, vec!["Ação", "Aventura"]);
        assert_eq!(meta.cover_url.as_deref(), Some("https://images.launchbox-app.com/hdbox.jpg"));
        assert_eq!(meta.hero_url.as_deref(), Some("https://images.launchbox-app.com/bg4k.jpg"));
    }

    #[test]
    fn parses_playstation_chihiro_and_nintendo_eshop_square_art() {
        assert_eq!(
            ps_resized("https://vulcan.dl.playstation.net/img/rnd/202010/game.png"),
            "https://image.api.playstation.com/vulcan/img/rnd/202010/game.png?w=512"
        );
        let chihiro = r#"{
            "links": [{
                "name": "Bloodborne™",
                "game_contentType": "Jogo completo",
                "images": [
                    {"type": 10, "url": "https://vulcan.dl.playstation.net/img/bb_sq.png"},
                    {"type": 12, "url": "https://vulcan.dl.playstation.net/img/bb_hero.jpg"}
                ]
            }]
        }"#;
        let (ps_sq, ps_hero) = parse_playstation_chihiro(chihiro, "Bloodborne").unwrap();
        assert_eq!(ps_sq, "https://image.api.playstation.com/vulcan/img/bb_sq.png?w=512");
        assert_eq!(ps_hero.as_deref(), Some("https://vulcan.dl.playstation.net/img/bb_hero.jpg"));

        let eshop = r#"{
            "response": {
                "docs": [{
                    "title": "The Legend of Zelda: Breath of the Wild",
                    "image_url_sq_s": "//fs-prod-cdn.nintendo-europe.com/media/zelda_sq.jpg",
                    "image_url_h2x1_s": "//fs-prod-cdn.nintendo-europe.com/media/zelda_hero.jpg"
                }]
            }
        }"#;
        let (nin_sq, nin_hero) = parse_nintendo_eshop(eshop, "The Legend of Zelda: Breath of the Wild").unwrap();
        assert_eq!(nin_sq, "https://fs-prod-cdn.nintendo-europe.com/media/zelda_sq.jpg");
        assert_eq!(nin_hero.as_deref(), Some("https://fs-prod-cdn.nintendo-europe.com/media/zelda_hero.jpg"));
    }
}
