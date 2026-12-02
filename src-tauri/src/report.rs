//! Gera a página personalizada (HTML único e autônomo) com diagnóstico + resultados dos jogos.

use crate::store::{self, Session};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

const TEMPLATE: &str = include_str!("../../report-template/report.html");
const PLACEHOLDER: &str = "/*__VONRYX_DATA__*/null";

#[derive(Serialize)]
struct GameReport {
    game_id: String,
    name: String,
    cover_url: Option<String>,
    hero_url: Option<String>,
    launcher: String,
    genres: Vec<String>,
    developer: Option<String>,
    release_year: Option<String>,
    sessions: Vec<Session>,
}

pub fn generate(games: &[crate::games::Game]) -> Result<PathBuf, String> {
    let diagnosis = store::load_diagnosis();
    let config = store::load_config();
    let owned_games;
    let catalog = if games.is_empty() {
        owned_games = crate::games::detect_all();
        &owned_games[..]
    } else {
        games
    };
    let meta_cache = store::load_metadata_cache();

    let mut by_game: BTreeMap<String, Vec<Session>> = BTreeMap::new();
    for s in store::load_sessions() {
        by_game.entry(s.game_id.clone()).or_default().push(s);
    }
    let mut game_reports: Vec<GameReport> = by_game
        .into_iter()
        .map(|(id, mut sessions)| {
            sessions.sort_by(|a, b| a.started_at.cmp(&b.started_at));
            let g = catalog.iter().find(|g| g.id == id);
            let mc = meta_cache.get(&id);
            GameReport {
                name: g.map(|g| g.name.clone()).unwrap_or_else(|| sessions[0].game_name.clone()),
                cover_url: g.and_then(|g| g.cover_url.clone()).or_else(|| mc.and_then(|m| m.cover_url.clone())),
                hero_url: g.and_then(|g| g.hero_url.clone()).or_else(|| mc.and_then(|m| m.hero_url.clone())),
                launcher: g.map(|g| g.launcher.clone()).unwrap_or_default(),
                genres: g
                    .map(|g| g.genres.clone())
                    .filter(|v| !v.is_empty())
                    .or_else(|| mc.map(|m| m.genres.clone()))
                    .unwrap_or_default(),
                developer: g.and_then(|g| g.developer.clone()).or_else(|| mc.and_then(|m| m.developer.clone())),
                release_year: g.and_then(|g| g.release_year.clone()).or_else(|| mc.and_then(|m| m.release_year.clone())),
                game_id: id,
                sessions,
            }
        })
        .collect();
    // Ordena por maior FPS médio (colocando jogos de monitoramento GPU por último)
    game_reports.sort_by(|a, b| {
        let fa = a.sessions.last().map(|s| s.metrics.avg_fps).unwrap_or(0.0);
        let fb = b.sessions.last().map(|s| s.metrics.avg_fps).unwrap_or(0.0);
        fb.partial_cmp(&fa).unwrap_or(std::cmp::Ordering::Equal)
    });

    let data = serde_json::json!({
        "generated_at": chrono::Local::now().to_rfc3339(),
        "user_name": config.user_name,
        "theme": config.theme,
        "app_version": env!("CARGO_PKG_VERSION"),
        "diagnosis": diagnosis,
        "games": game_reports,
    });
    // Evita fechar a tag <script> por engano com dados do usuário
    let json = serde_json::to_string(&data).map_err(|e| e.to_string())?.replace("</", "<\\/");
    let html = TEMPLATE.replace(PLACEHOLDER, &json);
    let path = store::dir("reports").join("VONRYX_Relatorio.html");
    std::fs::write(&path, html).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_has_placeholder() {
        assert!(TEMPLATE.contains(PLACEHOLDER));
        let p = generate(&[]).unwrap();
        let html = std::fs::read_to_string(&p).unwrap();
        assert!(!html.contains(PLACEHOLDER));
        assert!(html.contains("\"app_version\""));
    }
}
