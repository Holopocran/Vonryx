//! Conectores nativos opcionais de contas de lojas PC (zero dependência de Playnite ou GOG Galaxy).
//!
//! - Login oficial de cada loja via janela WebView2 isolada (`WebviewUrl::External`, sem expor IPC Tauri).
//! - Nenhuma senha é lida ou gravada pelo VONRYX; tokens de atualização opcionais (Xbox/Epic) são
//!   protegidos com DPAPI nativo do Windows (`crypt32.dll`, vinculados ao usuário atual).
//! - Os catálogos sincronizados ficam salvos localmente em `%LOCALAPPDATA%\VONRYX\store_catalogs\<loja>.json`.
//! - Usa apenas WinHTTP nativo (`winhttp.dll`) e zero crates extras, zero PowerShell e zero `schtasks`.

use crate::games::Game;
use crate::library_sync;
use crate::logger;
use crate::metadata::translate_genre;
use crate::store::{self, LibraryIntegrationsConfig};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Emitter, Manager, Url, WebviewUrl, WebviewWindowBuilder};

const AUTH_WINDOW_LABEL: &str = "store-auth";
const CALLBACK_HOST: &str = "vonryx.local";

// Credenciais públicas de clientes desktop oficiais/open-source (mesmas usadas no ecossistema Playnite)
const XBOX_CLIENT_ID: &str = "38cd2fa8-66fd-4760-afb2-405eb65d5b0c";
const XBOX_REDIRECT_URI: &str = "https://login.live.com/oauth20_desktop.srf";
const XBOX_SCOPE: &str = "Xboxlive.signin Xboxlive.offline_access";

const EPIC_CLIENT_ID: &str = "34a02cf8f4414e29b15921876da36f9a";
const EPIC_AUTH_BASIC: &str =
    "MzRhMDJjZjhmNDQxNGUyOWIxNTkyMTg3NmRhMzZmOWE6ZGFhZmJjY2M3Mzc3NDUwMzlkZmZlNTNkOTRmYzc2Y2Y=";

const UBISOFT_APP_ID: &str = "f35adcb5-1911-440c-b1c9-48fdc1701c68";
const UBISOFT_WEB_APP_ID: &str = "314d4fef-e568-454a-ae06-43e3bece12a6";
const UBISOFT_GENOME_ID: &str = "5b36b900-65d8-47f3-93c8-86bdaa48ab50";

const EA_OWNED_GAMES_HASH: &str =
    "779f1cd1355699752e20c0b3877847f4e3010ef5de131c248e98f8eff84f0718";
const EA_PLAYTIMES_HASH: &str =
    "3f09b35e06b75c74d8ec3e520a598ebb5e2992b1e1268b6dd3b8ed99b9fafb29";

const SUPPORTED_STORES: &[(&str, &str)] = &[
    ("xbox", "Xbox / PC Game Pass"),
    ("steam", "Steam"),
    ("epic", "Epic Games"),
    ("gog", "GOG"),
    ("ea", "EA app"),
    ("ubisoft", "Ubisoft Connect"),
    ("battlenet", "Battle.net"),
    ("rockstar", "Rockstar Games"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreConnectorStatus {
    pub store: String,
    pub label: String,
    pub connected: bool,
    pub account_name: Option<String>,
    pub game_count: usize,
    pub synced_at: Option<String>,
    pub can_silent_refresh: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreConnectorEvent {
    pub store: String,
    pub ok: bool,
    pub message: String,
    pub game_count: usize,
    pub account_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredCatalog {
    store: String,
    account_name: Option<String>,
    synced_at: String,
    games: Vec<Game>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredRefreshToken {
    refresh_token: String,
    #[serde(default)]
    account_id: Option<String>,
    #[serde(default)]
    account_name: Option<String>,
}

fn store_label(store: &str) -> Option<&'static str> {
    SUPPORTED_STORES
        .iter()
        .find(|(k, _)| *k == store)
        .map(|(_, l)| *l)
}

fn catalog_path(store: &str) -> PathBuf {
    store::dir("store_catalogs").join(format!("{store}.json"))
}

fn token_path(store: &str) -> PathBuf {
    store::dir("store_tokens").join(format!("{store}.dpapi"))
}

fn load_stored_catalog(store: &str) -> Option<StoredCatalog> {
    let raw = fs::read_to_string(catalog_path(store)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn ensure_store_enabled(store: &str) {
    let mut cfg = store::load_config();
    let lib = &mut cfg.library_integrations;
    let changed = match store {
        "xbox" if !lib.xbox => { lib.xbox = true; true }
        "steam" if !lib.steam => { lib.steam = true; true }
        "epic" if !lib.epic => { lib.epic = true; true }
        "gog" if !lib.gog => { lib.gog = true; true }
        "ea" if !lib.ea => { lib.ea = true; true }
        "ubisoft" if !lib.ubisoft => { lib.ubisoft = true; true }
        "battlenet" if !lib.battlenet => { lib.battlenet = true; true }
        "rockstar" if !lib.rockstar => { lib.rockstar = true; true }
        _ => false,
    };
    if changed {
        let _ = store::save_config(&cfg);
    }
}

fn save_stored_catalog(cat: &StoredCatalog) -> Result<(), String> {
    let path = catalog_path(&cat.store);
    let tmp = path.with_extension("tmp");
    let body = serde_json::to_string_pretty(cat).map_err(|e| e.to_string())?;
    fs::write(&tmp, body).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    ensure_store_enabled(&cat.store);
    Ok(())
}

fn has_refresh_token(store: &str) -> bool {
    matches!(store, "xbox" | "epic" | "steam" | "ubisoft") && (store == "steam" || token_path(store).is_file())
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Lista o estado de conexão de todas as lojas PC suportadas nativamente.
pub fn list_statuses() -> Vec<StoreConnectorStatus> {
    let cfg = store::load_config().library_integrations;
    SUPPORTED_STORES
        .iter()
        .map(|(key, label)| {
            if let Some(cat) = load_stored_catalog(key) {
                StoreConnectorStatus {
                    store: (*key).into(),
                    label: (*label).into(),
                    connected: true,
                    account_name: cat.account_name,
                    game_count: cat.games.len(),
                    synced_at: Some(cat.synced_at),
                    can_silent_refresh: has_refresh_token(key),
                }
            } else if *key == "steam" && !cfg.steam_id.trim().is_empty() {
                StoreConnectorStatus {
                    store: "steam".into(),
                    label: (*label).into(),
                    connected: true,
                    account_name: Some(cfg.steam_id.trim().to_string()),
                    game_count: 0,
                    synced_at: None,
                    can_silent_refresh: true,
                }
            } else {
                StoreConnectorStatus {
                    store: (*key).into(),
                    label: (*label).into(),
                    connected: false,
                    account_name: None,
                    game_count: 0,
                    synced_at: None,
                    can_silent_refresh: false,
                }
            }
        })
        .collect()
}

/// Carrega todos os jogos salvos pelos conectores nativos, respeitando as lojas ativas em Ajustes.
pub fn load_all_cached_games(cfg: &LibraryIntegrationsConfig) -> Vec<Game> {
    let mut out = Vec::new();
    for (key, _) in SUPPORTED_STORES {
        if let Some(cat) = load_stored_catalog(key) {
            for g in cat.games {
                if library_sync::launcher_enabled(&g.launcher, cfg) {
                    out.push(g);
                }
            }
        }
    }
    out
}

/// Remove o catálogo sincronizado e o token DPAPI de uma loja conectada.
pub fn disconnect_store(store_id: &str) -> Result<(), String> {
    let key = store_id.trim().to_lowercase();
    if store_label(&key).is_none() {
        return Err(format!("Loja não suportada: {store_id}"));
    }
    let cp = catalog_path(&key);
    if cp.exists() {
        let _ = fs::remove_file(cp);
    }
    let tp = token_path(&key);
    if tp.exists() {
        let _ = fs::remove_file(tp);
    }
    if key == "steam" {
        let mut cfg = store::load_config();
        cfg.library_integrations.steam_id.clear();
        let _ = store::save_config(&cfg);
    }
    logger::info("CONNECTOR", format!("loja desconectada: {key}"));
    Ok(())
}

/// Tenta atualizar silenciosamente sem reabrir navegador (Xbox/Epic com token DPAPI ou Steam com SteamID).
/// Retorna `Ok(Some(event))` se sincronizou silenciosamente, ou `Ok(None)` se precisa abrir login.
pub fn try_silent_refresh(
    app: &AppHandle,
    shared_games: &Arc<Mutex<Vec<Game>>>,
    store_id: &str,
) -> Result<Option<StoreConnectorEvent>, String> {
    let key = store_id.trim().to_lowercase();
    match key.as_str() {
        "xbox" => {
            let Some(tok) = load_refresh_token("xbox") else {
                return Ok(None);
            };
            match sync_xbox_with_refresh_token(&tok.refresh_token) {
                Ok(ev) => {
                    refresh_and_emit(app, shared_games, &ev);
                    Ok(Some(ev))
                }
                Err(e) => {
                    logger::warn("CONNECTOR", format!("xbox silent refresh expirou: {e}"));
                    Ok(None)
                }
            }
        }
        "epic" => {
            let Some(tok) = load_refresh_token("epic") else {
                return Ok(None);
            };
            match sync_epic_with_refresh_token(&tok.refresh_token) {
                Ok(ev) => {
                    refresh_and_emit(app, shared_games, &ev);
                    Ok(Some(ev))
                }
                Err(e) => {
                    logger::warn("CONNECTOR", format!("epic silent refresh expirou: {e}"));
                    Ok(None)
                }
            }
        }
        "steam" => {
            let cfg = store::load_config();
            let sid = cfg.library_integrations.steam_id.trim().to_string();
            if sid.is_empty() {
                return Ok(None);
            }
            let ev = finish_steam_connect(&sid)?;
            refresh_and_emit(app, shared_games, &ev);
            Ok(Some(ev))
        }
        "ubisoft" => {
            let Some(tok) = load_refresh_token("ubisoft") else {
                return Ok(None);
            };
            match sync_ubisoft_with_remember_me(&tok.refresh_token, tok.account_name) {
                Ok(ev) => {
                    refresh_and_emit(app, shared_games, &ev);
                    Ok(Some(ev))
                }
                Err(e) => {
                    logger::warn("CONNECTOR", format!("ubisoft silent refresh expirou: {e}"));
                    Ok(None)
                }
            }
        }
        _ => Ok(None),
    }
}

/// Abre a janela nativa WebView2 oficial da loja para conectar/sincronizar a conta do usuário.
pub fn open_store_auth(
    app: AppHandle,
    shared_games: Arc<Mutex<Vec<Game>>>,
    store_id: String,
    force_login: bool,
) -> Result<(), String> {
    let key = store_id.trim().to_lowercase();
    let label = store_label(&key).ok_or_else(|| format!("Loja não suportada: {store_id}"))?;

    // Se já conectado e não forçou re-login, tenta refresh silencioso antes de abrir janela
    if !force_login {
        if let Ok(Some(_)) = try_silent_refresh(&app, &shared_games, &key) {
            return Ok(());
        }
    }

    // Fecha qualquer janela anterior de login aberta
    if let Some(prev) = app.get_webview_window(AUTH_WINDOW_LABEL) {
        let _ = prev.close();
        std::thread::sleep(std::time::Duration::from_millis(120));
    }

    let start_url_str = initial_auth_url(&key)?;
    let start_url = Url::parse(&start_url_str).map_err(|e| format!("URL inválida: {e}"))?;

    let handled = Arc::new(AtomicBool::new(false));
    let injected = Arc::new(AtomicBool::new(false));
    let chunk_buf: Arc<Mutex<HashMap<usize, String>>> = Arc::new(Mutex::new(HashMap::new()));

    let mut builder = WebviewWindowBuilder::new(&app, AUTH_WINDOW_LABEL, WebviewUrl::External(start_url))
        .title(format!("VONRYX — Conectar {label}"))
        .inner_size(560.0, 740.0)
        .min_inner_size(460.0, 600.0)
        .center()
        .resizable(true)
        .focused(true);

    if let Some(init_js) = store_init_script(&key) {
        builder = builder.initialization_script(init_js);
    }

    let app_nav = app.clone();
    let games_nav = shared_games.clone();
    let key_nav = key.clone();
    let handled_nav = handled.clone();
    let chunks_nav = chunk_buf.clone();

    builder = builder.on_navigation(move |url| {
        let url_str = url.as_str();
        let host = url.host_str().unwrap_or("");

        // 1. Intercepta callback virtual local `https://vonryx.local/...` (nunca sai para a rede)
        if host.eq_ignore_ascii_case(CALLBACK_HOST) {
            // Steam OpenID return_to
            if key_nav == "steam" && url.path().starts_with("/steam-auth") {
                if !handled_nav.swap(true, Ordering::SeqCst) {
                    let full = url_str.to_string();
                    let app_c = app_nav.clone();
                    let games_c = games_nav.clone();
                    close_auth_window(&app_c);
                    std::thread::spawn(move || {
                        let ev = match extract_steam_id_from_openid(&full) {
                            Some(sid) => finish_steam_connect(&sid).unwrap_or_else(|e| err_event("steam", e)),
                            None => err_event("steam", "Não foi possível obter o SteamID64 no retorno da Steam.".into()),
                        };
                        refresh_and_emit(&app_c, &games_c, &ev);
                    });
                }
                return false;
            }

            // Chunks para payloads grandes: https://vonryx.local/vonryx-chunk/<idx>/<total>#<b64>
            if let Some(rest) = url.path().strip_prefix("/vonryx-chunk/") {
                let mut parts = rest.split('/');
                let idx = parts.next().and_then(|s| s.parse::<usize>().ok());
                let total = parts.next().and_then(|s| s.parse::<usize>().ok());
                let frag = url.fragment().unwrap_or("");
                if let (Some(i), Some(tot)) = (idx, total) {
                    let mut map = chunks_nav.lock().unwrap();
                    map.insert(i, frag.to_string());
                    if map.len() >= tot && tot > 0 && !handled_nav.swap(true, Ordering::SeqCst) {
                        let mut joined = String::new();
                        for k in 0..tot {
                            if let Some(seg) = map.get(&k) {
                                joined.push_str(seg);
                            }
                        }
                        map.clear();
                        drop(map);
                        dispatch_callback_payload(&app_nav, &games_nav, &key_nav, &joined);
                    }
                }
                return false;
            }

            // Callback direto: https://vonryx.local/vonryx-callback#<b64>
            if url.path().starts_with("/vonryx-callback") {
                if !handled_nav.swap(true, Ordering::SeqCst) {
                    let frag = url.fragment().unwrap_or("").to_string();
                    dispatch_callback_payload(&app_nav, &games_nav, &key_nav, &frag);
                }
                return false;
            }

            // Erro explícito do script de página
            if url.path().starts_with("/vonryx-error") {
                if !handled_nav.swap(true, Ordering::SeqCst) {
                    let msg = url
                        .fragment()
                        .and_then(decode_base64_utf8)
                        .unwrap_or_else(|| "Falha ao sincronizar a conta.".into());
                    let app_c = app_nav.clone();
                    close_auth_window(&app_c);
                    let ev = err_event(&key_nav, msg);
                    let _ = app_c.emit("store-connector-updated", &ev);
                }
                return false;
            }
            return false;
        }

        // 2. Xbox Microsoft Live OAuth redirect
        if key_nav == "xbox"
            && host.eq_ignore_ascii_case("login.live.com")
            && url.path().starts_with("/oauth20_desktop.srf")
        {
            if let Some(code) = extract_query_param(url_str, "code") {
                if !handled_nav.swap(true, Ordering::SeqCst) {
                    let app_c = app_nav.clone();
                    let games_c = games_nav.clone();
                    close_auth_window(&app_c);
                    std::thread::spawn(move || {
                        let ev = sync_xbox_with_code(&code).unwrap_or_else(|e| err_event("xbox", e));
                        refresh_and_emit(&app_c, &games_c, &ev);
                    });
                }
                return false;
            }
        }

        // 3. Ubisoft Connect: intercepta `nextUrl` (/ready) ANTES de o WebView2 abrir 404,
        // mantendo a página em `https://connect.ubisoft.com/login` para ler `PRODloginData`/`PRODrememberMe`
        if key_nav == "ubisoft"
            && host.eq_ignore_ascii_case("connect.ubisoft.com")
            && (url.path().starts_with("/ready") || url.path().starts_with("/change_domain"))
        {
            if !handled_nav.load(Ordering::SeqCst) {
                let app_e = app_nav.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(90));
                    if let Some(win) = app_e.get_webview_window(AUTH_WINDOW_LABEL) {
                        let _ = win.eval(UBISOFT_EXTRACT_SESSION_JS);
                    }
                });
            }
            return false;
        }

        true
    });

    let key_load = key.clone();
    let handled_load = handled.clone();
    let injected_load = injected.clone();

    builder = builder.on_page_load(move |window, payload| {
        if payload.event() != PageLoadEvent::Finished || handled_load.load(Ordering::SeqCst) {
            return;
        }
        let url_str = payload.url().as_str();
        let low = url_str.to_lowercase();

        match key_load.as_str() {
            "gog" => {
                // Usuário chegou em www.gog.com/account (sem estar na tela de login)
                if low.starts_with("https://www.gog.com/account")
                    && !low.contains("#openlogin")
                    && !low.contains("/auth")
                {
                    let _ = window.eval(GOG_SYNC_JS);
                }
            }
            "battlenet" => {
                if low.starts_with("https://account.battle.net/games")
                    || low.starts_with("https://account.battle.net/overview")
                    || low == "https://account.battle.net/"
                {
                    let _ = window.eval(BATTLENET_SYNC_JS);
                }
            }
            "epic" => {
                if low.contains("epicgames.com/id/api/redirect") {
                    let _ = window.eval(EPIC_EXTRACT_CODE_JS);
                } else if (low.starts_with("https://www.epicgames.com/account")
                    || low.starts_with("https://store.epicgames.com/"))
                    && !injected_load.swap(true, Ordering::SeqCst)
                {
                    let redir = format!(
                        "window.location.href = 'https://www.epicgames.com/id/api/redirect?clientId={EPIC_CLIENT_ID}&responseType=code';"
                    );
                    let _ = window.eval(&redir);
                }
            }
            "ea" => {
                // Após login, EA redireciona para ea.com/ (ou /pt-br etc.). Navega para /sales/deals para disparar drop-api com Bearer
                let on_ea_home = low.starts_with("https://www.ea.com/")
                    && !low.contains("/login")
                    && !low.contains("accounts.ea.com")
                    && !low.contains("signin");
                if on_ea_home && !low.contains("/sales/deals") && !injected_load.swap(true, Ordering::SeqCst) {
                    let _ = window.eval("window.location.href = 'https://www.ea.com/sales/deals';");
                }
            }
            "ubisoft" => {
                if low.starts_with("https://connect.ubisoft.com/ready")
                    || low.starts_with("https://connect.ubisoft.com/change_domain")
                    || low.contains("remembermeticket")
                {
                    let _ = window.eval(UBISOFT_EXTRACT_SESSION_JS);
                }
            }
            "rockstar" => {
                let on_rsg_site = (low.starts_with("https://www.rockstargames.com")
                    || low.starts_with("https://socialclub.rockstargames.com"))
                    && !low.contains("signin.rockstargames.com");
                if on_rsg_site {
                    let _ = window.eval(ROCKSTAR_EXTRACT_JS);
                }
            }
            _ => {}
        }
    });

    builder
        .build()
        .map_err(|e| format!("Não foi possível abrir janela de login ({label}): {e}"))?;

    logger::info("CONNECTOR", format!("janela de autenticacao aberta para {key}"));
    Ok(())
}

fn close_auth_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(AUTH_WINDOW_LABEL) {
        let _ = win.close();
    }
}

fn dispatch_callback_payload(
    app: &AppHandle,
    shared_games: &Arc<Mutex<Vec<Game>>>,
    store_key: &str,
    b64_fragment: &str,
) {
    let app_c = app.clone();
    let games_c = shared_games.clone();
    let key = store_key.to_string();
    let raw_b64 = b64_fragment.to_string();
    close_auth_window(&app_c);

    std::thread::spawn(move || {
        let ev = match decode_base64_utf8(&raw_b64) {
            None => err_event(&key, "Dados de retorno inválidos da loja.".into()),
            Some(json_str) => match key.as_str() {
                "gog" => finish_gog_callback(&json_str).unwrap_or_else(|e| err_event("gog", e)),
                "battlenet" => {
                    finish_battlenet_callback(&json_str).unwrap_or_else(|e| err_event("battlenet", e))
                }
                "epic" => finish_epic_callback(&json_str).unwrap_or_else(|e| err_event("epic", e)),
                "ea" => finish_ea_callback(&json_str).unwrap_or_else(|e| err_event("ea", e)),
                "ubisoft" => {
                    finish_ubisoft_callback(&json_str).unwrap_or_else(|e| err_event("ubisoft", e))
                }
                "rockstar" => {
                    finish_rockstar_callback(&json_str).unwrap_or_else(|e| err_event("rockstar", e))
                }
                _ => err_event(&key, "Conector desconhecido.".into()),
            },
        };
        refresh_and_emit(&app_c, &games_c, &ev);
    });
}

fn err_event(store: &str, message: String) -> StoreConnectorEvent {
    logger::warn("CONNECTOR", format!("{store}: {message}"));
    StoreConnectorEvent {
        store: store.into(),
        ok: false,
        message,
        game_count: 0,
        account_name: None,
    }
}

fn refresh_and_emit(
    app: &AppHandle,
    shared_games: &Arc<Mutex<Vec<Game>>>,
    ev: &StoreConnectorEvent,
) {
    if ev.ok {
        let detected = crate::games::detect_all();
        if let Ok(mut g) = shared_games.lock() {
            *g = detected.clone();
        }
        let _ = app.emit("games-updated", detected);
    }
    let _ = app.emit("store-connector-updated", ev);
}

fn initial_auth_url(store: &str) -> Result<String, String> {
    match store {
        "xbox" => Ok(format!(
            "https://login.live.com/oauth20_authorize.srf?client_id={}&response_type=code&approval_prompt=auto&scope={}&redirect_uri={}",
            XBOX_CLIENT_ID,
            url_encode(XBOX_SCOPE),
            url_encode(XBOX_REDIRECT_URI)
        )),
        "steam" => Ok(format!(
            "https://steamcommunity.com/openid/login?openid.ns={}&openid.mode=checkid_setup&openid.return_to={}&openid.realm={}&openid.identity={}&openid.claimed_id={}",
            url_encode("http://specs.openid.net/auth/2.0"),
            url_encode("https://vonryx.local/steam-auth"),
            url_encode("https://vonryx.local"),
            url_encode("http://specs.openid.net/auth/2.0/identifier_select"),
            url_encode("http://specs.openid.net/auth/2.0/identifier_select")
        )),
        "gog" => Ok("https://www.gog.com/account/".into()),
        "battlenet" => Ok("https://account.battle.net/games".into()),
        "epic" => {
            let redir = format!(
                "https://www.epicgames.com/id/api/redirect?clientId={EPIC_CLIENT_ID}&responseType=code"
            );
            Ok(format!(
                "https://www.epicgames.com/id/login?redirectUrl={}",
                url_encode(&redir)
            ))
        }
        "ea" => Ok("https://www.ea.com/login".into()),
        "ubisoft" => Ok(format!(
            "https://connect.ubisoft.com/login?appId={UBISOFT_APP_ID}&genomeId={UBISOFT_GENOME_ID}&lang=pt-BR&nextUrl={}",
            url_encode("https://connect.ubisoft.com/ready")
        )),
        "rockstar" => Ok("https://signin.rockstargames.com/connect/authorize/rsg?lang=pt-BR".into()),
        _ => Err(format!("Loja não suportada: {store}")),
    }
}

fn store_init_script(store: &str) -> Option<&'static str> {
    match store {
        "ea" => Some(EA_INIT_OBSERVER_JS),
        "ubisoft" => Some(UBISOFT_INIT_OBSERVER_JS),
        "rockstar" => Some(ROCKSTAR_INIT_OBSERVER_JS),
        _ => None,
    }
}

// =========================================================================
// SCRIPTS READ-ONLY DE SINCRONIZAÇÃO NA PÁGINA OFICIAL (SEM EXPOR IPC TAURI)
// =========================================================================

const GOG_SYNC_JS: &str = r#"
(async function() {
  if (window.__vonryxGogSyncing) return;
  window.__vonryxGogSyncing = true;
  const toB64 = (s) => {
    const bytes = new TextEncoder().encode(s);
    let bin = '';
    for (let i = 0; i < bytes.length; i += 0x8000) {
      bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    }
    return btoa(bin);
  };
  const sendData = (obj) => {
    const b64 = toB64(JSON.stringify(obj));
    const CHUNK = 350000;
    if (b64.length <= CHUNK) {
      window.location.href = 'https://vonryx.local/vonryx-callback#' + b64;
      return;
    }
    const total = Math.ceil(b64.length / CHUNK);
    let idx = 0;
    const next = () => {
      if (idx >= total) return;
      const part = b64.slice(idx * CHUNK, (idx + 1) * CHUNK);
      window.location.href = 'https://vonryx.local/vonryx-chunk/' + idx + '/' + total + '#' + part;
      idx++;
      if (idx < total) setTimeout(next, 25);
    };
    next();
  };
  try {
    let account = null;
    try {
      const r0 = await fetch('https://menu.gog.com/v1/account/basic', { credentials: 'include' });
      if (r0.ok) {
        const j0 = await r0.json();
        if (!j0 || !j0.isLoggedIn) {
          window.__vonryxGogSyncing = false;
          return;
        }
        account = j0.username || null;
      }
    } catch (_) {}

    const firstRes = await fetch('/account/getFilteredProducts?hiddenFlag=0&mediaType=1&page=1&sortBy=title', { credentials: 'include' });
    if (!firstRes.ok) {
      window.__vonryxGogSyncing = false;
      return;
    }
    const first = await firstRes.json();
    if (!first || !Array.isArray(first.products)) {
      window.__vonryxGogSyncing = false;
      return;
    }
    const items = [];
    const pushPage = (arr) => {
      for (const p of (arr || [])) {
        if (!p || p.isMovie || p.isGame === false || !p.title) continue;
        items.push({
          id: String(p.id || ''),
          title: String(p.title),
          image: p.image ? String(p.image) : '',
          year: p.releaseDate && p.releaseDate.date ? String(p.releaseDate.date).slice(0, 4) : '',
          category: p.category ? String(p.category) : ''
        });
      }
    };
    pushPage(first.products);
    const totalPages = Math.min(Number(first.totalPages || 1), 80);
    for (let page = 2; page <= totalPages; page++) {
      const r = await fetch('/account/getFilteredProducts?hiddenFlag=0&mediaType=1&page=' + page + '&sortBy=title', { credentials: 'include' });
      if (r.ok) {
        const j = await r.json();
        pushPage(j && j.products);
      }
    }
    sendData({ account, products: items });
  } catch (e) {
    window.__vonryxGogSyncing = false;
  }
})();
"#;

const BATTLENET_SYNC_JS: &str = r#"
(async function() {
  if (window.__vonryxBnetSyncing) return;
  window.__vonryxBnetSyncing = true;
  const toB64 = (s) => {
    const bytes = new TextEncoder().encode(s);
    let bin = '';
    for (let i = 0; i < bytes.length; i += 0x8000) {
      bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    }
    return btoa(bin);
  };
  try {
    const rSubs = await fetch('/api/games-and-subs', { credentials: 'include' });
    if (!rSubs.ok) {
      window.__vonryxBnetSyncing = false;
      return;
    }
    const subs = await rSubs.json();
    if (!subs || (!Array.isArray(subs.gameAccounts) && !subs.gameAccounts)) {
      window.__vonryxBnetSyncing = false;
      return;
    }
    let classic = { classicGames: [] };
    try {
      const rCl = await fetch('/api/classic-games', { credentials: 'include' });
      if (rCl.ok) classic = await rCl.json();
    } catch (_) {}
    let account = null;
    try {
      const rInfo = await fetch('/api/details', { credentials: 'include' });
      if (rInfo.ok) {
        const info = await rInfo.json();
        account = info && (info.battleTag || info.battletag || info.email) || null;
      }
    } catch (_) {}
    const payload = {
      account,
      gameAccounts: (subs.gameAccounts || []).map((g) => ({
        titleId: g.titleId || 0,
        localizedGameName: g.localizedGameName || '',
        gameAccountStatus: g.gameAccountStatus || ''
      })),
      classicGames: (classic.classicGames || []).map((c) => ({
        localizedGameName: c.localizedGameName || ''
      }))
    };
    window.location.href = 'https://vonryx.local/vonryx-callback#' + toB64(JSON.stringify(payload));
  } catch (_) {
    window.__vonryxBnetSyncing = false;
  }
})();
"#;

const EPIC_EXTRACT_CODE_JS: &str = r#"
(function() {
  if (window.__vonryxEpicDone) return;
  const txt = (document.body && (document.body.innerText || document.body.textContent)) || '';
  const m = txt.match(/"authorizationCode"\s*:\s*"([^"]+)"/);
  if (m && m[1]) {
    window.__vonryxEpicDone = true;
    const b64 = btoa(unescape(encodeURIComponent(JSON.stringify({ code: m[1] }))));
    window.location.href = 'https://vonryx.local/vonryx-callback#' + b64;
  }
})();
"#;

const EA_INIT_OBSERVER_JS: &str = r#"
(function() {
  if (window.__vonryxEaHooked) return;
  window.__vonryxEaHooked = true;
  let sent = false;
  const emitToken = (hdr) => {
    if (sent || !hdr || typeof hdr !== 'string') return;
    const m = hdr.match(/^Bearer\s+(.+)$/i);
    if (!m || m[1].length < 24) return;
    sent = true;
    const b64 = btoa(unescape(encodeURIComponent(JSON.stringify({ token: m[1].trim() }))));
    setTimeout(() => {
      window.location.href = 'https://vonryx.local/vonryx-callback#' + b64;
    }, 50);
  };
  const checkUrl = (u) => typeof u === 'string' && (u.includes('drop-api.ea.com') || u.includes('juno.ea.com') || u.includes('gateway.ea.com'));
  const origFetch = window.fetch;
  if (origFetch) {
    window.fetch = function(input, init) {
      try {
        const u = typeof input === 'string' ? input : (input && input.url) || '';
        if (checkUrl(u)) {
          const h = (init && init.headers) || (input && input.headers);
          if (h) {
            if (typeof h.get === 'function') emitToken(h.get('authorization') || h.get('Authorization'));
            else if (Array.isArray(h)) {
              for (const [k, v] of h) if (String(k).toLowerCase() === 'authorization') emitToken(v);
            } else {
              emitToken(h.Authorization || h.authorization);
            }
          }
        }
      } catch (_) {}
      return origFetch.apply(this, arguments);
    };
  }
  const origOpen = XMLHttpRequest.prototype.open;
  const origSetHeader = XMLHttpRequest.prototype.setRequestHeader;
  XMLHttpRequest.prototype.open = function(m, u) {
    this.__vxUrl = u;
    return origOpen.apply(this, arguments);
  };
  XMLHttpRequest.prototype.setRequestHeader = function(k, v) {
    try {
      if (checkUrl(this.__vxUrl) && String(k).toLowerCase() === 'authorization') emitToken(v);
    } catch (_) {}
    return origSetHeader.apply(this, arguments);
  };
})();
"#;

const UBISOFT_INIT_OBSERVER_JS: &str = r#"
(function() {
  if (window.__vonryxUbiHooked) return;
  window.__vonryxUbiHooked = true;
  // Limpa sessão antiga em cache se veio de um AppId descontinuado (evita ticket 403/401 antigo)
  try {
    const TARGET_APP = 'f35adcb5-1911-440c-b1c9-48fdc1701c68';
    if (location.hostname === 'connect.ubisoft.com' && localStorage.getItem('__vonryxUbiAppId') !== TARGET_APP) {
      localStorage.removeItem('PRODloginData');
      localStorage.removeItem('PRODrememberMe');
      localStorage.setItem('__vonryxUbiAppId', TARGET_APP);
    }
  } catch (_) {}
  const absorb = (j) => {
    if (!j || typeof j !== 'object') return;
    const prev = window.__vonryxUbiSession || {};
    const next = {
      ticket: j.ticket || prev.ticket || '',
      sessionId: j.sessionId || prev.sessionId || '',
      rememberMeTicket: j.rememberMeTicket || prev.rememberMeTicket || '',
      userId: j.userId || j.profileId || prev.userId || '',
      nameOnPlatform: j.nameOnPlatform || j.username || prev.nameOnPlatform || ''
    };
    if (next.ticket || next.rememberMeTicket) {
      window.__vonryxUbiSession = next;
    }
  };
  const origFetch = window.fetch;
  if (origFetch) {
    window.fetch = async function(input, init) {
      const resp = await origFetch.apply(this, arguments);
      try {
        const u = typeof input === 'string' ? input : (input && input.url) || '';
        if (u.includes('ubiservices.ubi.com') && u.includes('/sessions')) {
          resp.clone().json().then(absorb).catch(() => {});
        }
      } catch (_) {}
      return resp;
    };
  }
  const origOpen = XMLHttpRequest.prototype.open;
  const origSend = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.open = function(m, u) {
    this.__vxUbiUrl = typeof u === 'string' ? u : '';
    return origOpen.apply(this, arguments);
  };
  XMLHttpRequest.prototype.send = function() {
    if (this.__vxUbiUrl && this.__vxUbiUrl.includes('ubiservices.ubi.com') && this.__vxUbiUrl.includes('/sessions')) {
      this.addEventListener('load', () => {
        try {
          if (this.responseText) absorb(JSON.parse(this.responseText));
        } catch (_) {}
      });
    }
    return origSend.apply(this, arguments);
  };
})();
"#;

const UBISOFT_EXTRACT_SESSION_JS: &str = r#"
(function() {
  if (window.__vonryxUbiSent) return;
  const toB64 = (s) => {
    const bytes = new TextEncoder().encode(s);
    let bin = '';
    for (let i = 0; i < bytes.length; i += 0x8000) {
      bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    }
    return btoa(bin);
  };
  const mergeObj = (dst, obj, depth) => {
    if (!obj || typeof obj !== 'object' || depth > 3) return;
    if (typeof obj.ticket === 'string' && obj.ticket && !dst.ticket) dst.ticket = obj.ticket;
    if (typeof obj.sessionId === 'string' && obj.sessionId && !dst.sessionId) dst.sessionId = obj.sessionId;
    if (typeof obj.rememberMeTicket === 'string' && obj.rememberMeTicket && !dst.rememberMeTicket) dst.rememberMeTicket = obj.rememberMeTicket;
    if (typeof obj.userId === 'string' && obj.userId && !dst.userId) dst.userId = obj.userId;
    if (typeof obj.profileId === 'string' && obj.profileId && !dst.userId) dst.userId = obj.profileId;
    if (typeof obj.nameOnPlatform === 'string' && obj.nameOnPlatform && !dst.nameOnPlatform) dst.nameOnPlatform = obj.nameOnPlatform;
    if (typeof obj.username === 'string' && obj.username && !dst.nameOnPlatform) dst.nameOnPlatform = obj.username;
    for (const k of Object.keys(obj)) {
      const v = obj[k];
      if (v && typeof v === 'object' && !Array.isArray(v)) mergeObj(dst, v, depth + 1);
    }
  };
  const collectSession = () => {
    const out = { ticket: '', sessionId: '', rememberMeTicket: '', userId: '', nameOnPlatform: '' };
    if (window.__vonryxUbiSession) mergeObj(out, window.__vonryxUbiSession, 0);
    const priorityKeys = ['PRODloginData', 'PRODrememberMe', 'PRODlastProfile', 'loginData', 'rememberMe'];
    for (const store of [localStorage, sessionStorage]) {
      try {
        for (const k of priorityKeys) {
          const raw = store.getItem(k);
          if (!raw) continue;
          try { mergeObj(out, JSON.parse(raw), 0); } catch (_) {
            if (k.toLowerCase().includes('remember') && raw.length > 20 && !out.rememberMeTicket) {
              out.rememberMeTicket = raw.replace(/^"|"$/g, '');
            }
          }
        }
        for (let i = 0; i < store.length; i++) {
          const k = store.key(i);
          const raw = store.getItem(k) || '';
          if (k === 'ticket' && !out.ticket) out.ticket = raw;
          if (k === 'sessionId' && !out.sessionId) out.sessionId = raw;
          if (k === 'rememberMeTicket' && !out.rememberMeTicket) out.rememberMeTicket = raw;
          if (k === 'userId' && !out.userId) out.userId = raw;
          if (k === 'nameOnPlatform' && !out.nameOnPlatform) out.nameOnPlatform = raw;
          if (raw.startsWith('{') && (raw.includes('ticket') || raw.includes('Ticket') || raw.includes('sessionId') || raw.includes('nameOnPlatform'))) {
            try { mergeObj(out, JSON.parse(raw), 0); } catch (_) {}
          }
        }
      } catch (_) {}
    }
    if ((out.ticket && out.sessionId) || out.rememberMeTicket) return out;
    return null;
  };
  let tries = 0;
  const poll = () => {
    const s = collectSession();
    if (s) {
      window.__vonryxUbiSent = true;
      window.location.href = 'https://vonryx.local/vonryx-callback#' + toB64(JSON.stringify(s));
      return;
    }
    if (++tries < 20) {
      setTimeout(poll, 250);
    } else {
      window.__vonryxUbiSent = true;
      let keys = [];
      try { for (let i = 0; i < localStorage.length; i++) keys.push(localStorage.key(i)); } catch (_) {}
      const msg = 'Sessão Ubisoft não encontrada após login (chaves: ' + (keys.join(', ') || 'nenhuma') + '). Tente marcar "Manter conectado" e tentar novamente.';
      window.location.href = 'https://vonryx.local/vonryx-error#' + toB64(msg);
    }
  };
  poll();
})();
"#;

const ROCKSTAR_INIT_OBSERVER_JS: &str = r#"
(function() {
  if (window.__vonryxRsgHooked) return;
  window.__vonryxRsgHooked = true;
  const captureBearer = (hdr) => {
    if (!hdr || typeof hdr !== 'string') return;
    const m = hdr.match(/^Bearer\s+(.+)$/i);
    if (m && m[1].trim().length > 20) {
      window.__vonryxRsgToken = m[1].trim();
    }
  };
  const checkUrl = (u) => typeof u === 'string' && (u.includes('scapi.rockstargames.com') || u.includes('rockstargames.com'));
  const origFetch = window.fetch;
  if (origFetch) {
    window.fetch = function(input, init) {
      try {
        const u = typeof input === 'string' ? input : (input && input.url) || '';
        if (checkUrl(u)) {
          const h = (init && init.headers) || (input && input.headers);
          if (h) {
            if (typeof h.get === 'function') captureBearer(h.get('authorization') || h.get('Authorization'));
            else if (Array.isArray(h)) {
              for (const [k, v] of h) if (String(k).toLowerCase() === 'authorization') captureBearer(v);
            } else {
              captureBearer(h.Authorization || h.authorization);
            }
          }
        }
      } catch (_) {}
      return origFetch.apply(this, arguments);
    };
  }
  const origOpen = XMLHttpRequest.prototype.open;
  const origSetHeader = XMLHttpRequest.prototype.setRequestHeader;
  XMLHttpRequest.prototype.open = function(m, u) {
    this.__vxRsgUrl = typeof u === 'string' ? u : '';
    return origOpen.apply(this, arguments);
  };
  XMLHttpRequest.prototype.setRequestHeader = function(k, v) {
    try {
      if (checkUrl(this.__vxRsgUrl) && String(k).toLowerCase() === 'authorization') captureBearer(v);
    } catch (_) {}
    return origSetHeader.apply(this, arguments);
  };
})();
"#;

const ROCKSTAR_EXTRACT_JS: &str = r#"
(function() {
  if (window.__vonryxRsgSent) return;
  const toB64 = (s) => {
    const bytes = new TextEncoder().encode(s);
    let bin = '';
    for (let i = 0; i < bytes.length; i += 0x8000) {
      bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    }
    return btoa(bin);
  };
  const getCookie = (name) => {
    const m = document.cookie.match(new RegExp('(?:^|;\\s*)' + name + '=([^;]*)'));
    return m ? decodeURIComponent(m[1]) : '';
  };
  const getToken = () => {
    if (window.__vonryxRsgToken) return window.__vonryxRsgToken;
    const ck = getCookie('BearerToken');
    if (ck && ck.length > 20) return ck;
    return '';
  };
  let tries = 0;
  let navigatedProfile = false;
  const poll = () => {
    const tok = getToken();
    if (tok) {
      window.__vonryxRsgSent = true;
      window.location.href = 'https://vonryx.local/vonryx-callback#' + toB64(JSON.stringify({ token: tok }));
      return;
    }
    tries++;
    if (tries === 8 && !navigatedProfile && !location.pathname.includes('/profile')) {
      navigatedProfile = true;
      window.location.href = 'https://www.rockstargames.com/profile';
      return;
    }
    if (tries < 28) setTimeout(poll, 350);
  };
  poll();
})();
"#;

// =========================================================================
// CONECTOR 1: XBOX / PC GAME PASS (Microsoft Live OAuth → XBL → XSTS → TitleHub)
// =========================================================================

fn sync_xbox_with_code(code: &str) -> Result<StoreConnectorEvent, String> {
    let form = format!(
        "grant_type=authorization_code&code={}&scope={}&client_id={}&redirect_uri={}",
        url_encode(code),
        url_encode(XBOX_SCOPE),
        url_encode(XBOX_CLIENT_ID),
        url_encode(XBOX_REDIRECT_URI)
    );
    sync_xbox_from_token_form(&form)
}

fn sync_xbox_with_refresh_token(refresh_token: &str) -> Result<StoreConnectorEvent, String> {
    let form = format!(
        "grant_type=refresh_token&refresh_token={}&scope={}&client_id={}&redirect_uri={}",
        url_encode(refresh_token),
        url_encode(XBOX_SCOPE),
        url_encode(XBOX_CLIENT_ID),
        url_encode(XBOX_REDIRECT_URI)
    );
    sync_xbox_from_token_form(&form)
}

fn sync_xbox_from_token_form(form_body: &str) -> Result<StoreConnectorEvent, String> {
    let (status, tok_body) = https_request(
        "POST",
        "login.live.com",
        "/oauth20_token.srf",
        Some("Content-Type: application/x-www-form-urlencoded\r\nAccept: application/json\r\n"),
        Some(form_body.as_bytes()),
    )?;
    if status != 200 {
        return Err(format!("Falha no OAuth Microsoft (HTTP {status})."));
    }
    let tok_json: Value = serde_json::from_str(&tok_body).map_err(|e| format!("JSON OAuth inválido: {e}"))?;
    let access_token = tok_json
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or("access_token ausente na resposta Microsoft.")?;
    let refresh_token = tok_json
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(String::from);

    // 1. User Authenticate (XBL)
    let xbl_req = serde_json::json!({
        "RelyingParty": "http://auth.xboxlive.com",
        "TokenType": "JWT",
        "Properties": {
            "AuthMethod": "RPS",
            "SiteName": "user.auth.xboxlive.com",
            "RpsTicket": format!("d={access_token}")
        }
    });
    let xbl_bytes = serde_json::to_vec(&xbl_req).map_err(|e| e.to_string())?;
    let (xbl_st, xbl_body) = https_request(
        "POST",
        "user.auth.xboxlive.com",
        "/user/authenticate",
        Some("Content-Type: application/json\r\nAccept: application/json\r\nx-xbl-contract-version: 1\r\n"),
        Some(&xbl_bytes),
    )?;
    if xbl_st != 200 {
        return Err(format!("Falha na autenticação Xbox Live (HTTP {xbl_st})."));
    }
    let xbl_json: Value = serde_json::from_str(&xbl_body).map_err(|e| format!("JSON XBL inválido: {e}"))?;
    let xbl_token = xbl_json
        .get("Token")
        .and_then(|v| v.as_str())
        .ok_or("Token XBL ausente.")?;

    // 2. XSTS Authorize
    let xsts_req = serde_json::json!({
        "RelyingParty": "http://xboxlive.com",
        "TokenType": "JWT",
        "Properties": {
            "SandboxId": "RETAIL",
            "UserTokens": [xbl_token]
        }
    });
    let xsts_bytes = serde_json::to_vec(&xsts_req).map_err(|e| e.to_string())?;
    let (xsts_st, xsts_body) = https_request(
        "POST",
        "xsts.auth.xboxlive.com",
        "/xsts/authorize",
        Some("Content-Type: application/json\r\nAccept: application/json\r\nx-xbl-contract-version: 1\r\n"),
        Some(&xsts_bytes),
    )?;
    if xsts_st != 200 {
        return Err(format!("Conta sem perfil Xbox ativo ou autorização negada (HTTP {xsts_st})."));
    }
    let xsts_json: Value = serde_json::from_str(&xsts_body).map_err(|e| format!("JSON XSTS inválido: {e}"))?;
    let xsts_token = xsts_json
        .get("Token")
        .and_then(|v| v.as_str())
        .ok_or("Token XSTS ausente.")?;
    let xui = xsts_json
        .pointer("/DisplayClaims/xui/0")
        .ok_or("Claim XUI ausente.")?;
    let uhs = xui.get("uhs").and_then(|v| v.as_str()).ok_or("uhs ausente.")?;
    let xid = xui.get("xid").and_then(|v| v.as_str()).ok_or("XUID ausente.")?;
    let gamertag = xui
        .get("gtg")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let auth_hdr = format!(
        "Authorization: XBL3.0 x={uhs};{xsts_token}\r\nx-xbl-contract-version: 2\r\nAccept: application/json\r\nAccept-Language: pt-BR,en-US;q=0.9\r\n"
    );

    // 3. TitleHub — histórico e biblioteca Xbox/PC
    let th_path = format!("/users/xuid({xid})/titles/titlehistory/decoration/detail,image");
    let (th_st, th_body) = https_request("GET", "titlehub.xboxlive.com", &th_path, Some(&auth_hdr), None)?;
    if th_st != 200 {
        return Err(format!("Falha ao consultar biblioteca Xbox TitleHub (HTTP {th_st})."));
    }

    let mut games = parse_xbox_titlehub_json(&th_body);

    // 4. Playtime em lote (opcional — se falhar, mantém jogos normalmente)
    let title_ids: Vec<String> = games
        .iter()
        .filter_map(|g| g.id.strip_prefix("xbox:").map(String::from))
        .filter(|id| id.chars().all(|c| c.is_ascii_digit()))
        .take(200)
        .collect();
    if !title_ids.is_empty() {
        let stats_body = serde_json::json!({
            "arrangebyfield": "xuid",
            "xuids": [xid],
            "stats": title_ids.iter().map(|tid| serde_json::json!({"name": "MinutesPlayed", "titleid": tid})).collect::<Vec<_>>()
        });
        if let Ok(sb) = serde_json::to_vec(&stats_body) {
            let stats_hdr = format!("Content-Type: application/json\r\n{auth_hdr}");
            if let Ok((200, resp)) = https_request("POST", "userstats.xboxlive.com", "/batch", Some(&stats_hdr), Some(&sb)) {
                let mins_map = parse_xbox_minutes_json(&resp);
                for g in &mut games {
                    if let Some(tid) = g.id.strip_prefix("xbox:") {
                        if let Some(&mins) = mins_map.get(tid) {
                            g.playtime_mins = mins;
                        }
                    }
                }
            }
        }
    }

    if let Some(rt) = refresh_token {
        let _ = save_refresh_token(
            "xbox",
            &StoredRefreshToken {
                refresh_token: rt,
                account_id: Some(xid.to_string()),
                account_name: gamertag.clone(),
            },
        );
    }

    let count = games.len();
    save_stored_catalog(&StoredCatalog {
        store: "xbox".into(),
        account_name: gamertag.clone(),
        synced_at: now_iso(),
        games,
    })?;

    logger::info("CONNECTOR", format!("xbox sincronizado: {count} jogo(s)"));
    Ok(StoreConnectorEvent {
        store: "xbox".into(),
        ok: true,
        message: format!("Conta Xbox conectada · {count} jogos sincronizados"),
        game_count: count,
        account_name: gamertag,
    })
}

fn parse_xbox_titlehub_json(raw: &str) -> Vec<Game> {
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let Some(titles) = root.get("titles").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for t in titles {
        let kind = t.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if !kind.is_empty() && !kind.eq_ignore_ascii_case("Game") {
            continue;
        }
        let devices: Vec<&str> = t
            .get("devices")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
            .unwrap_or_default();
        // Prioriza títulos de PC / Windows / Play Anywhere; ignora apps mobile-only (iOS/Android)
        let is_pc = devices.iter().any(|d| {
            let dl = d.to_lowercase();
            dl == "pc" || dl.contains("win32") || dl.contains("windows")
        });
        if !devices.is_empty() && !is_pc {
            continue;
        }
        let Some(raw_name) = t.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let name = clean_xbox_display_name(raw_name);
        if name.len() < 2 {
            continue;
        }
        let title_id = t
            .get("titleId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| t.get("pfn").and_then(|v| v.as_str()).filter(|s| !s.is_empty()))
            .unwrap_or(&name);
        let id = format!("xbox:{title_id}");
        if !seen.insert(id.to_lowercase()) {
            continue;
        }

        let mut cover_url = t
            .get("displayImage")
            .and_then(|v| v.as_str())
            .filter(|s| s.starts_with("http"))
            .map(String::from);
        let mut hero_url = None;
        let mut square_url = None;
        if let Some(imgs) = t.get("images").and_then(|v| v.as_array()) {
            for img in imgs {
                let itype = img.get("type").and_then(|v| v.as_str()).unwrap_or("");
                let iurl = img.get("url").and_then(|v| v.as_str()).unwrap_or("");
                if !iurl.starts_with("http") {
                    continue;
                }
                if matches!(itype, "BoxArt" | "FeaturePromotionalSquareArt") && square_url.is_none() {
                    square_url = Some(iurl.to_string());
                }
                if matches!(itype, "Poster" | "BoxArt" | "BrandedKeyArt") {
                    cover_url = Some(iurl.to_string());
                } else if matches!(itype, "SuperHeroArt" | "TitledHeroArt") && hero_url.is_none() {
                    hero_url = Some(iurl.to_string());
                }
            }
        }

        let detail = t.get("detail");
        let developer = detail
            .and_then(|d| d.get("developerName"))
            .and_then(|v| v.as_str())
            .or_else(|| detail.and_then(|d| d.get("publisherName")).and_then(|v| v.as_str()))
            .map(|s| s.split('|').next().unwrap_or(s).trim().to_string())
            .filter(|s| !s.is_empty());
        let release_year = detail
            .and_then(|d| d.get("releaseDate"))
            .and_then(|v| v.as_str())
            .and_then(|s| s.get(0..4))
            .filter(|y| y.chars().all(|c| c.is_ascii_digit()))
            .map(String::from);
        let genres: Vec<String> = detail
            .and_then(|d| d.get("genres"))
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str())
                    .filter_map(translate_genre)
                    .take(4)
                    .collect()
            })
            .unwrap_or_default();

        out.push(Game {
            id,
            name,
            launcher: "Xbox".into(),
            install_dir: String::new(),
            installed: false,
            cover_url,
            hero_url,
            square_url,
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

fn parse_xbox_minutes_json(raw: &str) -> HashMap<String, u64> {
    let mut map = HashMap::new();
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return map;
    };
    if let Some(stats) = root.pointer("/statlistscollection/0/stats").and_then(|v| v.as_array()) {
        for s in stats {
            let tid = s.get("titleid").and_then(|v| v.as_str()).unwrap_or("");
            let val = s
                .get("value")
                .and_then(|v| v.as_str().and_then(|s| s.parse::<u64>().ok()).or_else(|| v.as_u64()));
            if !tid.is_empty() {
                if let Some(mins) = val {
                    map.insert(tid.to_string(), mins);
                }
            }
        }
    }
    map
}

fn clean_xbox_display_name(raw: &str) -> String {
    raw.replace("(PC)", "")
        .replace("(Windows)", "")
        .replace("for Windows 10", "")
        .replace("- Windows 10", "")
        .replace(['™', '®'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// =========================================================================
// CONECTOR 2: STEAM (OpenID 2.0 → captura SteamID64 + sincroniza cache online)
// =========================================================================

fn extract_steam_id_from_openid(url: &str) -> Option<String> {
    let claimed = extract_query_param(url, "openid.claimed_id")
        .or_else(|| extract_query_param(url, "openid.identity"))?;
    let id = claimed.trim_end_matches('/').rsplit('/').next()?;
    if id.len() == 17 && id.chars().all(|c| c.is_ascii_digit()) && id.starts_with("7656") {
        Some(id.to_string())
    } else {
        None
    }
}

fn finish_steam_connect(steam_id: &str) -> Result<StoreConnectorEvent, String> {
    let mut cfg = store::load_config();
    cfg.library_integrations.steam = true;
    cfg.library_integrations.steam_id = steam_id.to_string();
    store::save_config(&cfg)?;

    let online_count = library_sync::refresh_steam_online_cache(&cfg.library_integrations);
    // Salva um marcador leve de conexão (os jogos Steam em si já vêm de steam_uninstalled + cache online sem duplicar)
    save_stored_catalog(&StoredCatalog {
        store: "steam".into(),
        account_name: Some(steam_id.to_string()),
        synced_at: now_iso(),
        games: Vec::new(),
    })?;

    let msg = if online_count > 0 {
        format!("Conta Steam conectada ({steam_id}) · {online_count} jogos online sincronizados")
    } else {
        format!("Conta Steam conectada ({steam_id}) · perfil privado ou sem API key (catálogo local continua ativo)")
    };
    logger::info("CONNECTOR", format!("steam conectado: id={steam_id} online={online_count}"));
    Ok(StoreConnectorEvent {
        store: "steam".into(),
        ok: true,
        message: msg,
        game_count: online_count,
        account_name: Some(steam_id.to_string()),
    })
}

// =========================================================================
// CONECTOR 3: GOG (login oficial gog.com/account — zero GOG Galaxy!)
// =========================================================================

fn finish_gog_callback(json_str: &str) -> Result<StoreConnectorEvent, String> {
    let (account, games) = parse_gog_callback_json(json_str)?;
    let count = games.len();
    save_stored_catalog(&StoredCatalog {
        store: "gog".into(),
        account_name: account.clone(),
        synced_at: now_iso(),
        games,
    })?;
    logger::info("CONNECTOR", format!("gog sincronizado: {count} jogo(s)"));
    Ok(StoreConnectorEvent {
        store: "gog".into(),
        ok: true,
        message: format!("Conta GOG conectada · {count} jogos sincronizados"),
        game_count: count,
        account_name: account,
    })
}

fn parse_gog_callback_json(raw: &str) -> Result<(Option<String>, Vec<Game>), String> {
    let root: Value = serde_json::from_str(raw).map_err(|e| format!("JSON GOG inválido: {e}"))?;
    let account = root
        .get("account")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let products = root
        .get("products")
        .and_then(|v| v.as_array())
        .ok_or("Lista de jogos GOG ausente.")?;

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for p in products {
        let Some(title) = p.get("title").and_then(|v| v.as_str()).map(str::trim) else {
            continue;
        };
        if title.len() < 2 {
            continue;
        }
        let pid = p.get("id").and_then(|v| v.as_str()).unwrap_or(title);
        let id = format!("gog:{pid}");
        if !seen.insert(id.to_lowercase()) {
            continue;
        }
        let img = p.get("image").and_then(|v| v.as_str()).unwrap_or("").trim();
        let cover_url = if !img.is_empty() {
            let base = if img.starts_with("//") {
                format!("https:{img}")
            } else if img.starts_with("http") {
                img.to_string()
            } else {
                format!("https://{img}")
            };
            if base.ends_with(".jpg") || base.ends_with(".png") || base.ends_with(".webp") {
                Some(base)
            } else {
                Some(format!("{base}_product_card_v2_mobile_slider_639.jpg"))
            }
        } else {
            None
        };
        let year = p
            .get("year")
            .and_then(|v| v.as_str())
            .filter(|y| y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()))
            .map(String::from);
        let genres = p
            .get("category")
            .and_then(|v| v.as_str())
            .and_then(translate_genre)
            .map(|g| vec![g])
            .unwrap_or_default();

        out.push(Game {
            id,
            name: title.to_string(),
            launcher: "GOG".into(),
            install_dir: String::new(),
            installed: false,
            cover_url,
            hero_url: None,
            square_url: None,
            exe_path: None,
            launch_args: Vec::new(),
            custom: false,
            genres,
            developer: None,
            release_year: year,
            playtime_mins: 0,
        });
    }
    Ok((account, out))
}

// =========================================================================
// CONECTOR 4: BATTLE.NET (login oficial account.battle.net)
// =========================================================================

fn finish_battlenet_callback(json_str: &str) -> Result<StoreConnectorEvent, String> {
    let (account, games) = parse_battlenet_callback_json(json_str)?;
    let count = games.len();
    save_stored_catalog(&StoredCatalog {
        store: "battlenet".into(),
        account_name: account.clone(),
        synced_at: now_iso(),
        games,
    })?;
    logger::info("CONNECTOR", format!("battlenet sincronizado: {count} jogo(s)"));
    Ok(StoreConnectorEvent {
        store: "battlenet".into(),
        ok: true,
        message: format!("Conta Battle.net conectada · {count} jogos sincronizados"),
        game_count: count,
        account_name: account,
    })
}

fn parse_battlenet_callback_json(raw: &str) -> Result<(Option<String>, Vec<Game>), String> {
    let root: Value = serde_json::from_str(raw).map_err(|e| format!("JSON Battle.net inválido: {e}"))?;
    let account = root
        .get("account")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let mut out = Vec::new();
    let mut seen = HashSet::new();

    if let Some(accs) = root.get("gameAccounts").and_then(|v| v.as_array()) {
        for g in accs {
            let status = g.get("gameAccountStatus").and_then(|v| v.as_str()).unwrap_or("");
            if status.eq_ignore_ascii_case("BANNED") {
                continue;
            }
            let Some(name) = g.get("localizedGameName").and_then(|v| v.as_str()).map(str::trim) else {
                continue;
            };
            if name.len() < 2 || name.to_lowercase().contains("public test") {
                continue;
            }
            let norm = name.to_lowercase();
            if !seen.insert(norm) {
                continue;
            }
            let tid = g.get("titleId").and_then(|v| v.as_i64()).unwrap_or(0);
            let id = if tid > 0 {
                format!("bnet:{tid}")
            } else {
                format!("bnet:{}", slugify(name))
            };
            out.push(Game {
                id,
                name: name.to_string(),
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
    }

    if let Some(classics) = root.get("classicGames").and_then(|v| v.as_array()) {
        for c in classics {
            let Some(name) = c.get("localizedGameName").and_then(|v| v.as_str()).map(str::trim) else {
                continue;
            };
            if name.len() < 2 || !seen.insert(name.to_lowercase()) {
                continue;
            }
            out.push(Game {
                id: format!("bnet:classic:{}", slugify(name)),
                name: name.to_string(),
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
    }

    Ok((account, out))
}

// =========================================================================
// CONECTOR 5: EPIC GAMES (OAuth oficial → library-service + catalog API)
// =========================================================================

fn finish_epic_callback(json_str: &str) -> Result<StoreConnectorEvent, String> {
    let root: Value = serde_json::from_str(json_str).map_err(|e| format!("JSON Epic inválido: {e}"))?;
    let code = root
        .get("code")
        .and_then(|v| v.as_str())
        .ok_or("Código de autorização Epic ausente.")?;
    let form = format!(
        "grant_type=authorization_code&code={}&token_type=eg1",
        url_encode(code)
    );
    sync_epic_from_token_form(&form)
}

fn sync_epic_with_refresh_token(refresh_token: &str) -> Result<StoreConnectorEvent, String> {
    let form = format!(
        "grant_type=refresh_token&refresh_token={}&token_type=eg1",
        url_encode(refresh_token)
    );
    sync_epic_from_token_form(&form)
}

fn sync_epic_from_token_form(form_body: &str) -> Result<StoreConnectorEvent, String> {
    let hdr = format!(
        "Authorization: basic {EPIC_AUTH_BASIC}\r\nContent-Type: application/x-www-form-urlencoded\r\nAccept: application/json\r\n"
    );
    let (st, body) = https_request(
        "POST",
        "account-public-service-prod03.ol.epicgames.com",
        "/account/api/oauth/token",
        Some(&hdr),
        Some(form_body.as_bytes()),
    )?;
    if st != 200 {
        return Err(format!("Falha no login OAuth da Epic Games (HTTP {st})."));
    }
    let tok: Value = serde_json::from_str(&body).map_err(|e| format!("JSON token Epic inválido: {e}"))?;
    let access_token = tok
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or("access_token Epic ausente.")?;
    let refresh_token = tok.get("refresh_token").and_then(|v| v.as_str()).map(String::from);
    let account_id = tok.get("account_id").and_then(|v| v.as_str()).map(String::from);
    let display_name = tok.get("displayName").and_then(|v| v.as_str()).map(String::from);

    let bearer = format!("Authorization: bearer {access_token}\r\nAccept: application/json\r\n");

    // 1. Lista todos os itens Windows da biblioteca Epic (paginando nextCursor)
    let mut records: Vec<(String, String, String)> = Vec::new(); // (namespace, catalogItemId, appName)
    let mut cursor: Option<String> = None;
    for _ in 0..30 {
        let path = match &cursor {
            Some(c) => format!(
                "/library/api/public/items?includeMetadata=true&platform=Windows&cursor={}",
                url_encode(c)
            ),
            None => "/library/api/public/items?includeMetadata=true&platform=Windows".to_string(),
        };
        let (lst, lbody) = https_request(
            "GET",
            "library-service.live.use1a.on.epicgames.com",
            &path,
            Some(&bearer),
            None,
        )?;
        if lst != 200 {
            return Err(format!("Falha ao ler biblioteca Epic (HTTP {lst})."));
        }
        let lj: Value = serde_json::from_str(&lbody).map_err(|e| format!("JSON biblioteca Epic inválido: {e}"))?;
        if let Some(arr) = lj.get("records").and_then(|v| v.as_array()) {
            for r in arr {
                let ns = r.get("namespace").and_then(|v| v.as_str()).unwrap_or("");
                let cid = r.get("catalogItemId").and_then(|v| v.as_str()).unwrap_or("");
                let app_name = r.get("appName").and_then(|v| v.as_str()).unwrap_or("");
                if ns.is_empty() || cid.is_empty() || ns == "ue" {
                    continue;
                }
                records.push((ns.to_string(), cid.to_string(), app_name.to_string()));
            }
        }
        cursor = lj
            .pointer("/responseMetadata/nextCursor")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from);
        if cursor.is_none() {
            break;
        }
    }

    // 2. Playtime opcional
    let mut playtime_by_artifact: HashMap<String, u64> = HashMap::new();
    if let Some(ref aid) = account_id {
        let ppath = format!("/library/api/public/playtime/account/{aid}/all");
        if let Ok((200, pbody)) = https_request(
            "GET",
            "library-service.live.use1a.on.epicgames.com",
            &ppath,
            Some(&bearer),
            None,
        ) {
            if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&pbody) {
                for it in items {
                    if let (Some(art), Some(secs)) = (
                        it.get("artifactId").and_then(|v| v.as_str()),
                        it.get("totalTime").and_then(|v| v.as_u64()),
                    ) {
                        playtime_by_artifact.insert(art.to_string(), secs / 60);
                    }
                }
            }
        }
    }

    // 3. Agrupa por namespace para consultar metadados em lote (até 25 por chamada)
    let mut by_ns: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for (ns, cid, app_name) in records {
        by_ns.entry(ns).or_default().push((cid, app_name));
    }

    let mut games = Vec::new();
    let mut seen = HashSet::new();

    for (ns, pairs) in by_ns {
        let app_by_cid: HashMap<String, String> = pairs.iter().cloned().collect();
        for chunk in pairs.chunks(25) {
            let query_ids: String = chunk
                .iter()
                .map(|(cid, _)| format!("id={}", url_encode(cid)))
                .collect::<Vec<_>>()
                .join("&");
            let cpath = format!(
                "/catalog/api/shared/namespace/{}/bulk/items?{}&includeDLCDetails=false&includeMainGameDetails=false&country=BR&locale=pt-BR",
                url_encode(&ns),
                query_ids
            );
            let Ok((200, cbody)) = https_request(
                "GET",
                "catalog-public-service-prod06.ol.epicgames.com",
                &cpath,
                Some(&bearer),
                None,
            ) else {
                continue;
            };
            let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&cbody) else {
                continue;
            };
            for (cid, item) in map {
                if let Some(mut g) = parse_epic_catalog_item(&cid, &item, app_by_cid.get(&cid).map(String::as_str)) {
                    if let Some(app_name) = app_by_cid.get(&cid) {
                        if let Some(&mins) = playtime_by_artifact.get(app_name) {
                            g.playtime_mins = mins;
                        }
                    }
                    if seen.insert(g.id.to_lowercase()) {
                        games.push(g);
                    }
                }
            }
        }
    }

    if let Some(rt) = refresh_token {
        let _ = save_refresh_token(
            "epic",
            &StoredRefreshToken {
                refresh_token: rt,
                account_id,
                account_name: display_name.clone(),
            },
        );
    }

    let count = games.len();
    save_stored_catalog(&StoredCatalog {
        store: "epic".into(),
        account_name: display_name.clone(),
        synced_at: now_iso(),
        games,
    })?;

    logger::info("CONNECTOR", format!("epic sincronizado: {count} jogo(s)"));
    Ok(StoreConnectorEvent {
        store: "epic".into(),
        ok: true,
        message: format!("Conta Epic Games conectada · {count} jogos sincronizados"),
        game_count: count,
        account_name: display_name,
    })
}

fn parse_epic_catalog_item(cid: &str, item: &Value, app_name: Option<&str>) -> Option<Game> {
    if item.get("mainGameItem").is_some() {
        return None;
    }
    let cats = item.get("categories").and_then(|v| v.as_array());
    if let Some(arr) = cats {
        let has_games = arr.iter().any(|c| {
            let p = c.get("path").and_then(|v| v.as_str()).unwrap_or("");
            p == "games" || p.starts_with("games/")
        });
        let is_engine = arr.iter().any(|c| {
            c.get("path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .starts_with("engines")
        });
        if is_engine || !has_games {
            return None;
        }
    }
    let title = item.get("title").and_then(|v| v.as_str())?.trim();
    if title.len() < 2 {
        return None;
    }
    let app_id = app_name
        .filter(|s| !s.is_empty())
        .or_else(|| {
            item.get("releaseInfo")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|r| r.get("appId"))
                .and_then(|v| v.as_str())
        })
        .unwrap_or(cid);

    let mut cover_url = None;
    let mut hero_url = None;
    if let Some(imgs) = item.get("keyImages").and_then(|v| v.as_array()) {
        for img in imgs {
            let itype = img.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let url = img.get("url").and_then(|v| v.as_str()).unwrap_or("");
            if !url.starts_with("http") {
                continue;
            }
            if matches!(itype, "DieselGameBoxTall" | "OfferImageTall" | "Thumbnail") {
                cover_url = Some(url.to_string());
            } else if matches!(itype, "DieselGameBox" | "OfferImageWide" | "DieselStoreFrontWide")
                && hero_url.is_none()
            {
                hero_url = Some(url.to_string());
            }
        }
    }
    let developer = item
        .get("developer")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    Some(Game {
        id: format!("epic:{app_id}"),
        name: title.to_string(),
        launcher: "Epic Games".into(),
        install_dir: String::new(),
        installed: false,
        cover_url,
        hero_url,
        square_url: None,
        exe_path: None,
        launch_args: Vec::new(),
        custom: false,
        genres: Vec::new(),
        developer,
        release_year: None,
        playtime_mins: 0,
    })
}

// =========================================================================
// CONECTOR 6: EA APP (login oficial ea.com → Juno GraphQL ownedGameProducts)
// =========================================================================

fn finish_ea_callback(json_str: &str) -> Result<StoreConnectorEvent, String> {
    let root: Value = serde_json::from_str(json_str).map_err(|e| format!("JSON EA inválido: {e}"))?;
    let token = root
        .get("token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or("Token Bearer da EA ausente.")?;

    let hdr = format!("Authorization: Bearer {token}\r\nAccept: application/json\r\n");
    let mut all_games = Vec::new();
    let mut seen = HashSet::new();
    let mut slugs: Vec<String> = Vec::new();
    let mut offset = Some("0".to_string());

    for _ in 0..20 {
        let Some(off) = offset.take() else { break };
        let vars = serde_json::json!({
            "isMac": false,
            "addFieldsToPreloadGames": true,
            "locale": "en",
            "limit": 500,
            "next": off,
            "type": ["DIGITAL_FULL_GAME", "PACKAGED_FULL_GAME"],
            "entitlementEnabled": true,
            "storefronts": ["EA", "STEAM", "EPIC"],
            "ownershipMethods": [
                "UNKNOWN", "ASSOCIATION", "PURCHASE", "REDEMPTION", "GIFT_RECEIPT",
                "ENTITLEMENT_GRANT", "DIRECT_ENTITLEMENT", "PRE_ORDER_PURCHASE",
                "VAULT", "XGP_VAULT", "STEAM", "STEAM_VAULT", "STEAM_SUBSCRIPTION",
                "EPIC", "EPIC_VAULT", "EPIC_SUBSCRIPTION"
            ],
            "platforms": ["PC"]
        });
        let vars_enc = url_encode(&vars.to_string());
        let ext_enc = url_encode(&format!(
            r#"{{"persistedQuery":{{"version":1,"sha256Hash":"{EA_OWNED_GAMES_HASH}"}}}}"#
        ));
        let path = format!(
            "/graphql?operationName=getPreloadedOwnedGames&variables={vars_enc}&extensions={ext_enc}"
        );
        let (st, body) = https_request(
            "GET",
            "service-aggregation-layer.juno.ea.com",
            &path,
            Some(&hdr),
            None,
        )?;
        if st != 200 {
            return Err(format!("Falha ao consultar biblioteca EA (HTTP {st})."));
        }
        let (page_games, next_cursor, page_slugs) = parse_ea_owned_games_json(&body);
        for g in page_games {
            if seen.insert(g.id.to_lowercase()) {
                all_games.push(g);
            }
        }
        slugs.extend(page_slugs);
        offset = next_cursor;
    }

    // Playtime opcional via persistedQuery GetGamePlayTimes
    if !slugs.is_empty() {
        let mut pt_map: HashMap<String, u64> = HashMap::new();
        for chunk in slugs.chunks(100) {
            let vars = serde_json::json!({ "gameSlugs": chunk });
            let path = format!(
                "/graphql?operationName=GetGamePlayTimes&variables={}&extensions={}",
                url_encode(&vars.to_string()),
                url_encode(&format!(
                    r#"{{"persistedQuery":{{"version":1,"sha256Hash":"{EA_PLAYTIMES_HASH}"}}}}"#
                ))
            );
            if let Ok((200, pbody)) = https_request(
                "GET",
                "service-aggregation-layer.juno.ea.com",
                &path,
                Some(&hdr),
                None,
            ) {
                if let Ok(pv) = serde_json::from_str::<Value>(&pbody) {
                    if let Some(items) = pv.pointer("/data/me/recentGames/items").and_then(|v| v.as_array()) {
                        for it in items {
                            if let (Some(slug), Some(secs)) = (
                                it.get("gameSlug").and_then(|v| v.as_str()),
                                it.get("totalPlayTimeSeconds").and_then(|v| v.as_u64()),
                            ) {
                                pt_map.insert(slug.to_string(), secs / 60);
                            }
                        }
                    }
                }
            }
        }
        for g in &mut all_games {
            let slug = g.id.strip_prefix("ea:").unwrap_or("");
            if let Some(&mins) = pt_map.get(slug) {
                g.playtime_mins = mins;
            }
        }
    }

    let count = all_games.len();
    save_stored_catalog(&StoredCatalog {
        store: "ea".into(),
        account_name: Some("EA Account".into()),
        synced_at: now_iso(),
        games: all_games,
    })?;

    logger::info("CONNECTOR", format!("ea sincronizado: {count} jogo(s)"));
    Ok(StoreConnectorEvent {
        store: "ea".into(),
        ok: true,
        message: format!("Conta EA conectada · {count} jogos sincronizados"),
        game_count: count,
        account_name: Some("EA Account".into()),
    })
}

fn parse_ea_owned_games_json(raw: &str) -> (Vec<Game>, Option<String>, Vec<String>) {
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return (Vec::new(), None, Vec::new());
    };
    let owned = root.pointer("/data/me/ownedGameProducts");
    let next = owned
        .and_then(|o| o.get("next"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from);

    let mut games = Vec::new();
    let mut slugs = Vec::new();
    if let Some(items) = owned.and_then(|o| o.get("items")).and_then(|v| v.as_array()) {
        for it in items {
            let Some(prod) = it.get("product") else {
                continue;
            };
            let Some(name) = prod.get("name").and_then(|v| v.as_str()).map(str::trim) else {
                continue;
            };
            if name.len() < 2 {
                continue;
            }
            let slug = prod
                .get("gameSlug")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| it.get("originOfferId").and_then(|v| v.as_str()).filter(|s| !s.is_empty()))
                .or_else(|| prod.get("id").and_then(|v| v.as_str()))
                .unwrap_or(name);
            if let Some(gs) = prod.get("gameSlug").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                slugs.push(gs.to_string());
            }
            let cover_url = prod
                .pointer("/baseItem/packArt/path")
                .or_else(|| prod.pointer("/baseItem/boxArt/path"))
                .and_then(|v| v.as_str())
                .filter(|s| s.starts_with("http"))
                .map(String::from);
            let hero_url = prod
                .pointer("/baseItem/keyArt/path")
                .and_then(|v| v.as_str())
                .filter(|s| s.starts_with("http"))
                .map(String::from);

            games.push(Game {
                id: format!("ea:{slug}"),
                name: name.replace(['™', '®'], "").trim().to_string(),
                launcher: "EA app".into(),
                install_dir: String::new(),
                installed: false,
                cover_url,
                hero_url,
                square_url: None,
                exe_path: None,
                launch_args: Vec::new(),
                custom: false,
                genres: Vec::new(),
                developer: Some("Electronic Arts".into()),
                release_year: None,
                playtime_mins: 0,
            });
        }
    }
    (games, next, slugs)
}

// =========================================================================
// CONECTOR 7: UBISOFT CONNECT (login oficial connect.ubisoft.com → GraphQL AllGames)
// =========================================================================

fn ubisoft_exchange_remember_me_for_app(
    remember_me: &str,
    app_id: &str,
) -> Result<(String, String, Option<String>, Option<String>), String> {
    let body_bytes = br#"{"rememberMe":true}"#;
    let hdr = format!(
        "Authorization: rm_v1 t={remember_me}\r\nUbi-AppId: {app_id}\r\nContent-Type: application/json\r\nAccept: application/json\r\nOrigin: https://connect.ubisoft.com\r\nReferer: https://connect.ubisoft.com/\r\n"
    );
    let (st, resp) = https_request(
        "POST",
        "public-ubiservices.ubi.com",
        "/v3/profiles/sessions",
        Some(&hdr),
        Some(body_bytes),
    )?;
    if st == 200 {
        let v: Value = serde_json::from_str(&resp).map_err(|e| format!("JSON sessão Ubisoft inválido: {e}"))?;
        let ticket = v.get("ticket").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let sid = v.get("sessionId").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let next_rm = v
            .get("rememberMeTicket")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from);
        let name = v
            .get("nameOnPlatform")
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        if !ticket.is_empty() && !sid.is_empty() {
            return Ok((ticket, sid, next_rm, name));
        }
    }
    let excerpt: String = resp.chars().take(180).collect();
    logger::warn("CONNECTOR", format!("ubisoft sessions app_id={app_id} HTTP {st}: {excerpt}"));
    Err(format!("Falha ao renovar sessão Ubisoft (HTTP {st})."))
}

fn ubisoft_exchange_remember_me(
    remember_me: &str,
) -> Result<(String, String, String, Option<String>, Option<String>), String> {
    let mut last_err = String::new();
    for app_id in [UBISOFT_APP_ID, UBISOFT_WEB_APP_ID] {
        match ubisoft_exchange_remember_me_for_app(remember_me, app_id) {
            Ok((ticket, sid, next_rm, name)) => {
                return Ok((app_id.to_string(), ticket, sid, next_rm, name));
            }
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

fn sync_ubisoft_with_remember_me(
    remember_me: &str,
    fallback_account: Option<String>,
) -> Result<StoreConnectorEvent, String> {
    let (app_id, ticket, session_id, next_rm, name) = ubisoft_exchange_remember_me(remember_me)?;
    sync_ubisoft_with_session(
        &app_id,
        &ticket,
        &session_id,
        next_rm.as_deref().or(Some(remember_me)),
        name.or(fallback_account),
    )
}

fn finish_ubisoft_callback(json_str: &str) -> Result<StoreConnectorEvent, String> {
    let root: Value = serde_json::from_str(json_str).map_err(|e| format!("JSON Ubisoft inválido: {e}"))?;
    let mut ticket = root
        .get("ticket")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let mut session_id = root
        .get("sessionId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let mut remember_me = root
        .get("rememberMeTicket")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let mut account = root
        .get("nameOnPlatform")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let mut active_app_id = UBISOFT_APP_ID.to_string();

    if (ticket.is_empty() || session_id.is_empty()) && remember_me.is_some() {
        let rm = remember_me.clone().unwrap();
        let (aid, t, sid, next_rm, name) = ubisoft_exchange_remember_me(&rm)?;
        active_app_id = aid;
        ticket = t;
        session_id = sid;
        if next_rm.is_some() {
            remember_me = next_rm;
        }
        if account.is_none() {
            account = name;
        }
    }

    if ticket.is_empty() || session_id.is_empty() {
        return Err("Sessão Ubisoft incompleta (ticket/sessionId ausentes).".into());
    }

    match sync_ubisoft_with_session(&active_app_id, &ticket, &session_id, remember_me.as_deref(), account.clone()) {
        Ok(ev) => Ok(ev),
        Err(first_err) => {
            // Se o ticket veio expirado ou o AppId primário não tem escopo GraphQL, emite novo ticket casado via rememberMeTicket
            if let Some(rm) = remember_me {
                logger::info("CONNECTOR", format!("ubisoft renovando ticket via rememberMe ({first_err})"));
                let alt_app = if active_app_id == UBISOFT_APP_ID {
                    UBISOFT_WEB_APP_ID
                } else {
                    UBISOFT_APP_ID
                };
                if let Ok((t2, sid2, next_rm, name2)) = ubisoft_exchange_remember_me_for_app(&rm, alt_app) {
                    if let Ok(ev) = sync_ubisoft_with_session(
                        alt_app,
                        &t2,
                        &sid2,
                        next_rm.as_deref().or(Some(&rm)),
                        name2.or_else(|| account.clone()),
                    ) {
                        return Ok(ev);
                    }
                }
                if let Ok((t3, sid3, next_rm3, name3)) = ubisoft_exchange_remember_me_for_app(&rm, &active_app_id) {
                    return sync_ubisoft_with_session(
                        &active_app_id,
                        &t3,
                        &sid3,
                        next_rm3.as_deref().or(Some(&rm)),
                        name3.or(account),
                    );
                }
            }
            Err(first_err)
        }
    }
}

fn sync_ubisoft_with_session(
    app_id: &str,
    ticket: &str,
    session_id: &str,
    remember_me: Option<&str>,
    account: Option<String>,
) -> Result<StoreConnectorEvent, String> {
    let gql = serde_json::json!({
        "operationName": "AllGames",
        "variables": { "owned": true },
        "query": "query AllGames { viewer { id ...ownedGamesList } } \
                  fragment gameProps on Game { id spaceId name } \
                  fragment ownedGameProps on Game { ...gameProps viewer { meta { id ownedPlatformGroups { id name type } } } } \
                  fragment ownedGamesList on User { ownedGames: games(filterBy: {isOwned: true}) { totalCount nodes { ...ownedGameProps } } }"
    });
    let payload = serde_json::to_vec(&gql).map_err(|e| e.to_string())?;

    let mut games = Vec::new();
    let mut succeeded = false;

    let hdr = format!(
        "Authorization: Ubi_v1 t={ticket}\r\nUbi-AppId: {app_id}\r\nUbi-SessionId: {session_id}\r\nContent-Type: application/json\r\nAccept: application/json\r\nOrigin: https://connect.ubisoft.com\r\nReferer: https://connect.ubisoft.com/\r\n"
    );
    let (st, body) = https_request(
        "POST",
        "public-ubiservices.ubi.com",
        "/v1/profiles/me/uplay/graphql",
        Some(&hdr),
        Some(&payload),
    )?;
    if st == 200 {
        games = parse_ubisoft_graphql_json(&body);
        succeeded = true;
    } else {
        let excerpt: String = body.chars().take(180).collect();
        logger::warn("CONNECTOR", format!("ubisoft graphql app_id={app_id} HTTP {st}: {excerpt}"));
    }

    // Fallback para endpoint REST de jogos possuídos caso o GraphQL retorne vazio ou erro
    if !succeeded || games.is_empty() {
        let rest_hdr = format!(
            "Authorization: Ubi_v1 t={ticket}\r\nUbi-AppId: {app_id}\r\nUbi-SessionId: {session_id}\r\nAccept: application/json\r\nOrigin: https://connect.ubisoft.com\r\nReferer: https://connect.ubisoft.com/\r\n"
        );
        match https_request(
            "GET",
            "public-ubiservices.ubi.com",
            "/v1/profiles/me/club/aggregation/website/games/owned",
            Some(&rest_hdr),
            None,
        ) {
            Ok((200, rbody)) => {
                let fallback = parse_ubisoft_owned_rest_json(&rbody);
                if !fallback.is_empty() {
                    games = fallback;
                    succeeded = true;
                }
            }
            Ok((rst, rbody)) => {
                let excerpt: String = rbody.chars().take(160).collect();
                logger::warn("CONNECTOR", format!("ubisoft rest owned app_id={app_id} HTTP {rst}: {excerpt}"));
            }
            Err(_) => {}
        }
    }

    if !succeeded {
        return Err(format!("Falha ao consultar biblioteca Ubisoft Connect (HTTP {st})."));
    }

    if let Some(rm) = remember_me {
        let _ = save_refresh_token(
            "ubisoft",
            &StoredRefreshToken {
                refresh_token: rm.to_string(),
                account_id: None,
                account_name: account.clone(),
            },
        );
    }

    let count = games.len();
    save_stored_catalog(&StoredCatalog {
        store: "ubisoft".into(),
        account_name: account.clone(),
        synced_at: now_iso(),
        games,
    })?;

    logger::info("CONNECTOR", format!("ubisoft sincronizado: {count} jogo(s)"));
    Ok(StoreConnectorEvent {
        store: "ubisoft".into(),
        ok: true,
        message: format!("Conta Ubisoft Connect conectada · {count} jogos sincronizados"),
        game_count: count,
        account_name: account,
    })
}

fn parse_ubisoft_owned_rest_json(raw: &str) -> Vec<Game> {
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let arr = root
        .as_array()
        .or_else(|| root.get("games").and_then(|v| v.as_array()));
    let Some(items) = arr else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for it in items {
        let Some(name) = it
            .get("name")
            .or_else(|| it.get("title"))
            .and_then(|v| v.as_str())
            .map(str::trim)
        else {
            continue;
        };
        if name.len() < 2 {
            continue;
        }
        let sid = it
            .get("spaceId")
            .or_else(|| it.get("id"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(name);
        let id = format!("ubisoft:{sid}");
        if !seen.insert(id.to_lowercase()) {
            continue;
        }
        let cover_url = it
            .get("boxartUrl")
            .or_else(|| it.get("thumbnailUrl"))
            .and_then(|v| v.as_str())
            .filter(|s| s.starts_with("http"))
            .map(String::from);
        out.push(Game {
            id,
            name: name.replace(['™', '®'], "").trim().to_string(),
            launcher: "Ubisoft Connect".into(),
            install_dir: String::new(),
            installed: false,
            cover_url,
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
// CONECTOR 8: ROCKSTAR GAMES (Social Club login → scapi getbasicprofile/getprofile)
// =========================================================================

pub(crate) fn map_rockstar_title(raw_code: &str) -> Option<(&'static str, &'static str)> {
    let low = raw_code.trim().to_lowercase();
    let norm = low
        .trim_end_matches("_pc")
        .trim_end_matches("_pcros")
        .trim_end_matches("_rgl")
        .trim_end_matches("_steam")
        .trim_end_matches("_epic");
    match norm {
        "gta5" | "gtav" => Some(("gta5", "Grand Theft Auto V")),
        "gta5_gen9" | "gtav_gen9" | "gtavenhanced" | "gta5enhanced" => {
            Some(("gta5_gen9", "Grand Theft Auto V Enhanced"))
        }
        "rdr" | "rdr1" => Some(("rdr", "Red Dead Redemption")),
        "rdr2" | "rdr2_sp" | "rdr2_rdo" | "rdo" => Some(("rdr2", "Red Dead Redemption 2")),
        "lanoire" | "lan" => Some(("lanoire", "L.A. Noire")),
        "lanoirevr" | "lanvr" => Some(("lanoirevr", "L.A. Noire: The VR Case Files")),
        "mp3" | "maxpayne3" => Some(("mp3", "Max Payne 3")),
        "bully" => Some(("bully", "Bully: Scholarship Edition")),
        "gta4" | "gtaiv" => Some(("gta4", "Grand Theft Auto IV")),
        "gtasa" => Some(("gtasa", "Grand Theft Auto: San Andreas")),
        "gta3" => Some(("gta3", "Grand Theft Auto III")),
        "gtavc" => Some(("gtavc", "Grand Theft Auto: Vice City")),
        "gta3unreal" => Some(("gta3unreal", "Grand Theft Auto III – The Definitive Edition")),
        "gtavcunreal" => Some(("gtavcunreal", "Grand Theft Auto: Vice City – The Definitive Edition")),
        "gtasaunreal" => Some(("gtasaunreal", "Grand Theft Auto: San Andreas – The Definitive Edition")),
        _ => None,
    }
}

fn finish_rockstar_callback(json_str: &str) -> Result<StoreConnectorEvent, String> {
    let root: Value = serde_json::from_str(json_str).map_err(|e| format!("JSON Rockstar inválido: {e}"))?;
    let token = root
        .get("token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("Token Bearer da Rockstar ausente.")?;

    let hdr = format!(
        "Authorization: Bearer {token}\r\nX-Requested-With: XMLHttpRequest\r\nAccept: application/json\r\nOrigin: https://www.rockstargames.com\r\nReferer: https://www.rockstargames.com/\r\n"
    );

    let (st_basic, body_basic) = https_request(
        "GET",
        "scapi.rockstargames.com",
        "/profile/getbasicprofile",
        Some(&hdr),
        None,
    )?;
    if st_basic != 200 {
        let excerpt: String = body_basic.chars().take(180).collect();
        logger::warn("CONNECTOR", format!("rockstar getbasicprofile HTTP {st_basic}: {excerpt}"));
        return Err(format!("Falha ao consultar perfil Rockstar Games (HTTP {st_basic})."));
    }

    let basic_json: Value =
        serde_json::from_str(&body_basic).map_err(|e| format!("JSON perfil Rockstar inválido: {e}"))?;
    let nickname = basic_json
        .pointer("/accounts/0/rockstarAccount/name")
        .or_else(|| basic_json.pointer("/rockstarAccount/name"))
        .or_else(|| basic_json.get("nickname"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let mut games = Vec::new();
    let mut seen = HashSet::new();

    if let Some(ref nick) = nickname {
        let prof_path = format!("/profile/getprofile?nickname={}&maxFriends=3", url_encode(nick));
        match https_request("GET", "scapi.rockstargames.com", &prof_path, Some(&hdr), None) {
            Ok((200, prof_body)) => {
                for g in parse_rockstar_profile_json(&prof_body) {
                    if seen.insert(g.id.to_lowercase()) {
                        games.push(g);
                    }
                }
            }
            Ok((pst, pbody)) => {
                let excerpt: String = pbody.chars().take(180).collect();
                logger::warn("CONNECTOR", format!("rockstar getprofile HTTP {pst}: {excerpt}"));
            }
            Err(e) => logger::warn("CONNECTOR", format!("rockstar getprofile erro: {e}")),
        }
    }

    // Complementa também com jogos detectados nos logs locais do Rockstar Games Launcher (ex.: comprados e ainda não jogados)
    for g in library_sync::rockstar_uninstalled() {
        if seen.insert(g.id.to_lowercase()) {
            games.push(g);
        }
    }

    let count = games.len();
    save_stored_catalog(&StoredCatalog {
        store: "rockstar".into(),
        account_name: nickname.clone(),
        synced_at: now_iso(),
        games,
    })?;

    logger::info("CONNECTOR", format!("rockstar sincronizado: {count} jogo(s)"));
    Ok(StoreConnectorEvent {
        store: "rockstar".into(),
        ok: true,
        message: format!("Conta Rockstar Games conectada · {count} jogos sincronizados"),
        game_count: count,
        account_name: nickname,
    })
}

fn parse_rockstar_profile_json(raw: &str) -> Vec<Game> {
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let owned = root
        .pointer("/accounts/0/rockstarAccount/gamesOwned")
        .or_else(|| root.pointer("/rockstarAccount/gamesOwned"))
        .and_then(|v| v.as_array());
    let Some(items) = owned else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for it in items {
        let plat = it.get("platform").and_then(|v| v.as_str()).unwrap_or("");
        if !plat.is_empty() {
            let pl = plat.to_lowercase();
            if !pl.contains("pc") && pl != "sc" && pl != "win" {
                continue;
            }
        }
        let raw_name = it
            .get("name")
            .or_else(|| it.get("title"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if raw_name.is_empty() || raw_name.eq_ignore_ascii_case("launcher") {
            continue;
        }
        let (slug, display_name) = match map_rockstar_title(raw_name) {
            Some((s, n)) => (s.to_string(), n.to_string()),
            None => (slugify(raw_name), raw_name.to_string()),
        };
        let id = format!("rockstar:{slug}");
        if !seen.insert(id.to_lowercase()) {
            continue;
        }
        out.push(Game {
            id,
            name: display_name,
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

fn parse_ubisoft_graphql_json(raw: &str) -> Vec<Game> {
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let Some(nodes) = root.pointer("/data/viewer/ownedGames/nodes").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for n in nodes {
        let Some(name) = n.get("name").and_then(|v| v.as_str()).map(str::trim) else {
            continue;
        };
        if name.len() < 2 {
            continue;
        }
        // Se a resposta traz plataformas possuídas, mantém jogos PC (ou quando lista está vazia)
        if let Some(groups) = n
            .pointer("/viewer/meta/ownedPlatformGroups")
            .and_then(|v| v.as_array())
        {
            if !groups.is_empty() {
                let has_pc = groups.iter().any(|g| {
                    let t = g.get("type").and_then(|v| v.as_str()).unwrap_or("").to_uppercase();
                    let nm = g.get("name").and_then(|v| v.as_str()).unwrap_or("").to_uppercase();
                    t == "PC" || nm == "PC" || t.contains("UPLAY")
                });
                if !has_pc {
                    continue;
                }
            }
        }
        let sid = n
            .get("spaceId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| n.get("id").and_then(|v| v.as_str()))
            .unwrap_or(name);
        let id = format!("ubisoft:{sid}");
        if !seen.insert(id.to_lowercase()) {
            continue;
        }
        out.push(Game {
            id,
            name: name.replace(['™', '®'], "").trim().to_string(),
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
// WINDOWS DPAPI NATIVO (crypt32.dll) — PROTEÇÃO LOCAL DE REFRESH TOKENS
// =========================================================================

#[repr(C)]
struct DataBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        p_data_in: *const DataBlob,
        sz_data_descr: *const u16,
        p_optional_entropy: *const DataBlob,
        pv_reserved: *mut c_void,
        p_prompt_struct: *mut c_void,
        dw_flags: u32,
        p_data_out: *mut DataBlob,
    ) -> i32;

    fn CryptUnprotectData(
        p_data_in: *const DataBlob,
        ppsz_data_descr: *mut *mut u16,
        p_optional_entropy: *const DataBlob,
        pv_reserved: *mut c_void,
        p_prompt_struct: *mut c_void,
        dw_flags: u32,
        p_data_out: *mut DataBlob,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(hmem: *mut c_void) -> *mut c_void;
}

pub(crate) fn dpapi_protect_secret(plain: &str) -> Option<String> {
    let cipher = dpapi_protect(plain.as_bytes())?;
    Some(format!("dpapi:{}", encode_base64(&cipher)))
}

pub(crate) fn dpapi_unprotect_secret(stored: &str) -> Option<String> {
    let b64 = stored.strip_prefix("dpapi:")?;
    let cipher = decode_base64_bytes(b64)?;
    let plain = dpapi_unprotect(&cipher)?;
    String::from_utf8(plain).ok()
}

fn dpapi_protect(plain: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let mut in_buf = plain.to_vec();
        let in_blob = DataBlob {
            cb_data: in_buf.len() as u32,
            pb_data: in_buf.as_mut_ptr(),
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        let ok = CryptProtectData(
            &in_blob,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        );
        if ok == 0 || out_blob.pb_data.is_null() {
            return None;
        }
        let slice = std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize).to_vec();
        LocalFree(out_blob.pb_data as *mut c_void);
        Some(slice)
    }
}

fn dpapi_unprotect(cipher: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let mut in_buf = cipher.to_vec();
        let in_blob = DataBlob {
            cb_data: in_buf.len() as u32,
            pb_data: in_buf.as_mut_ptr(),
        };
        let mut out_blob = DataBlob {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        let ok = CryptUnprotectData(
            &in_blob,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        );
        if ok == 0 || out_blob.pb_data.is_null() {
            return None;
        }
        let slice = std::slice::from_raw_parts(out_blob.pb_data, out_blob.cb_data as usize).to_vec();
        LocalFree(out_blob.pb_data as *mut c_void);
        Some(slice)
    }
}

fn save_refresh_token(store: &str, tok: &StoredRefreshToken) -> Result<(), String> {
    let raw = serde_json::to_vec(tok).map_err(|e| e.to_string())?;
    let enc = dpapi_protect(&raw).ok_or("Falha ao proteger token com DPAPI do Windows.")?;
    fs::write(token_path(store), enc).map_err(|e| e.to_string())
}

fn load_refresh_token(store: &str) -> Option<StoredRefreshToken> {
    let enc = fs::read(token_path(store)).ok()?;
    let dec = dpapi_unprotect(&enc)?;
    serde_json::from_slice(&dec).ok()
}

// =========================================================================
// WINHTTP NATIVO (GET / POST COM HEADERS E CORPO — ZERO CRATES EXTRAS)
// =========================================================================

type HInternet = *mut c_void;
const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
const INTERNET_DEFAULT_HTTPS_PORT: u16 = 443;

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(ua: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> HInternet;
    fn WinHttpSetTimeouts(h: HInternet, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
    fn WinHttpConnect(h: HInternet, host: *const u16, port: u16, reserved: u32) -> HInternet;
    fn WinHttpOpenRequest(
        h: HInternet,
        verb: *const u16,
        path: *const u16,
        ver: *const u16,
        referer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> HInternet;
    fn WinHttpSendRequest(
        h: HInternet,
        headers: *const u16,
        headers_len: u32,
        opt: *mut c_void,
        opt_len: u32,
        total_len: u32,
        ctx: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(h: HInternet, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        h: HInternet,
        level: u32,
        name: *const u16,
        buf: *mut c_void,
        buf_len: *mut u32,
        idx: *mut u32,
    ) -> i32;
    fn WinHttpQueryDataAvailable(h: HInternet, avail: *mut u32) -> i32;
    fn WinHttpReadData(h: HInternet, buf: *mut c_void, to_read: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(h: HInternet) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn https_request(
    method: &str,
    host: &str,
    path: &str,
    extra_headers: Option<&str>,
    body: Option<&[u8]>,
) -> Result<(u32, String), String> {
    unsafe {
        let ua = wide("VONRYX/0.3.2 (Windows NT 10.0; Win64; x64)");
        let session = WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        );
        if session.is_null() {
            return Err("Falha ao inicializar sessão WinHTTP.".into());
        }
        WinHttpSetTimeouts(session, 8000, 10000, 15000, 20000);

        let host_w = wide(host);
        let conn = WinHttpConnect(session, host_w.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0);
        if conn.is_null() {
            WinHttpCloseHandle(session);
            return Err(format!("Falha ao conectar em {host}."));
        }

        let verb_w = wide(method);
        let path_w = wide(path);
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
            return Err(format!("Falha ao preparar requisição para {host}."));
        }

        let hdr_w = extra_headers.map(wide);
        let (hdr_ptr, hdr_len) = match &hdr_w {
            Some(v) => (v.as_ptr(), u32::MAX),
            None => (std::ptr::null(), 0),
        };
        let (body_ptr, body_len) = match body {
            Some(b) if !b.is_empty() => (b.as_ptr() as *mut c_void, b.len() as u32),
            _ => (std::ptr::null_mut(), 0),
        };

        let sent = WinHttpSendRequest(req, hdr_ptr, hdr_len, body_ptr, body_len, body_len, 0) != 0
            && WinHttpReceiveResponse(req, std::ptr::null_mut()) != 0;

        let mut status: u32 = 0;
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
        }

        let mut bytes = Vec::new();
        let max_bytes = if status == 200 { 16 * 1024 * 1024 } else { 64 * 1024 };
        if sent {
            let mut avail: u32 = 0;
            while WinHttpQueryDataAvailable(req, &mut avail) != 0 && avail > 0 {
                let mut chunk = vec![0u8; avail as usize];
                let mut read: u32 = 0;
                if WinHttpReadData(req, chunk.as_mut_ptr() as *mut c_void, avail, &mut read) == 0 || read == 0 {
                    break;
                }
                bytes.extend_from_slice(&chunk[..read as usize]);
                if bytes.len() >= max_bytes {
                    break;
                }
            }
        }

        WinHttpCloseHandle(req);
        WinHttpCloseHandle(conn);
        WinHttpCloseHandle(session);

        if !sent {
            return Err(format!("Sem resposta de {host}. Verifique sua conexão."));
        }
        Ok((status, String::from_utf8_lossy(&bytes).into_owned()))
    }
}

// =========================================================================
// UTILITÁRIOS (URL ENCODE/DECODE, QUERY PARAMS, BASE64 UTF-8)
// =========================================================================

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn extract_query_param(url: &str, key: &str) -> Option<String> {
    let q = url.split_once('?')?.1.split('#').next().unwrap_or("");
    for pair in q.split('&') {
        let (k, v) = pair.split_once('=')?;
        if k == key {
            return Some(url_decode(v));
        }
    }
    None
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn decode_base64_bytes(input: &str) -> Option<Vec<u8>> {
    let mut table = [255u8; 256];
    for (i, b) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        .iter()
        .enumerate()
    {
        table[*b as usize] = i as u8;
    }
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .map(|b| match b {
            b'-' => b'+',
            b'_' => b'/',
            other => other,
        })
        .collect();
    if clean.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits: u8 = 0;
    for b in clean {
        if b == b'=' {
            break;
        }
        let v = table[b as usize];
        if v == 255 {
            continue;
        }
        acc = (acc << 6) | (v as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

fn decode_base64_utf8(input: &str) -> Option<String> {
    String::from_utf8(decode_base64_bytes(input)?).ok()
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_steam_openid_id64() {
        let cb = "https://vonryx.local/steam-auth?openid.mode=id_res&openid.claimed_id=https%3A%2F%2Fsteamcommunity.com%2Fopenid%2Fid%2F76561198012345678";
        assert_eq!(
            extract_steam_id_from_openid(cb).as_deref(),
            Some("76561198012345678")
        );
        assert_eq!(extract_steam_id_from_openid("https://vonryx.local/steam-auth?openid.mode=cancel"), None);
    }

    #[test]
    fn parses_xbox_titlehub_and_minutes() {
        let sample = r#"{
            "titles": [
                {
                    "titleId": "1717113201",
                    "pfn": "Microsoft.624F8B84B80_8wekyb3d8bbwe",
                    "type": "Game",
                    "name": "Forza Horizon 5 (PC)",
                    "devices": ["PC", "XboxSeries"],
                    "displayImage": "https://store-images.s-microsoft.com/fh5.jpg",
                    "images": [
                        {"type": "Poster", "url": "https://store-images.s-microsoft.com/fh5_poster.jpg"},
                        {"type": "SuperHeroArt", "url": "https://store-images.s-microsoft.com/fh5_hero.jpg"}
                    ],
                    "detail": {
                        "developerName": "Playground Games | Turn 10",
                        "releaseDate": "2021-11-09T00:00:00Z",
                        "genres": ["Racing & flying"]
                    }
                },
                {
                    "titleId": "9999",
                    "type": "Game",
                    "name": "Console Only Title",
                    "devices": ["XboxOne"]
                },
                {
                    "titleId": "8888",
                    "type": "App",
                    "name": "Xbox Accessories",
                    "devices": ["PC"]
                }
            ]
        }"#;
        let games = parse_xbox_titlehub_json(sample);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, "xbox:1717113201");
        assert_eq!(games[0].name, "Forza Horizon 5");
        assert_eq!(games[0].developer.as_deref(), Some("Playground Games"));
        assert_eq!(games[0].release_year.as_deref(), Some("2021"));
        assert_eq!(
            games[0].cover_url.as_deref(),
            Some("https://store-images.s-microsoft.com/fh5_poster.jpg")
        );
        assert_eq!(
            games[0].hero_url.as_deref(),
            Some("https://store-images.s-microsoft.com/fh5_hero.jpg")
        );

        let stats = r#"{"statlistscollection":[{"stats":[{"titleid":"1717113201","value":"615"}]}]}"#;
        let mins = parse_xbox_minutes_json(stats);
        assert_eq!(mins.get("1717113201"), Some(&615));
    }

    #[test]
    fn parses_gog_and_battlenet_callbacks() {
        let gog_json = r#"{
            "account": "geralt_br",
            "products": [
                {"id": "1207664643", "title": "The Witcher 3: Wild Hunt", "image": "//images-4.gog-statics.com/w3", "year": "2015", "category": "Role-playing"}
            ]
        }"#;
        let (acc, gog) = parse_gog_callback_json(gog_json).unwrap();
        assert_eq!(acc.as_deref(), Some("geralt_br"));
        assert_eq!(gog.len(), 1);
        assert_eq!(gog[0].id, "gog:1207664643");
        assert_eq!(gog[0].release_year.as_deref(), Some("2015"));
        assert!(gog[0].cover_url.as_deref().unwrap().starts_with("https://images-4.gog-statics.com/w3"));

        let bnet_json = r#"{
            "account": "Hero#1234",
            "gameAccounts": [
                {"titleId": 4613486, "localizedGameName": "Diablo IV", "gameAccountStatus": "ACTIVE"},
                {"titleId": 4613487, "localizedGameName": "Diablo IV Public Test Realm", "gameAccountStatus": "ACTIVE"}
            ],
            "classicGames": [
                {"localizedGameName": "Diablo II (2000)"}
            ]
        }"#;
        let (bacc, bnet) = parse_battlenet_callback_json(bnet_json).unwrap();
        assert_eq!(bacc.as_deref(), Some("Hero#1234"));
        assert_eq!(bnet.len(), 2);
        assert_eq!(bnet[0].name, "Diablo IV");
        assert_eq!(bnet[1].name, "Diablo II (2000)");
    }

    #[test]
    fn parses_ea_and_ubisoft_graphql_responses() {
        let ea_json = r#"{
            "data": {
                "me": {
                    "ownedGameProducts": {
                        "next": null,
                        "items": [
                            {
                                "originOfferId": "Origin.OFR.50.0001",
                                "product": {
                                    "id": "p1",
                                    "name": "Battlefield™ 2042",
                                    "gameSlug": "battlefield-2042",
                                    "baseItem": {
                                        "packArt": { "path": "https://cdn.ea.com/bf2042.jpg" }
                                    }
                                }
                            }
                        ]
                    }
                }
            }
        }"#;
        let (ea, next, slugs) = parse_ea_owned_games_json(ea_json);
        assert!(next.is_none());
        assert_eq!(slugs, vec!["battlefield-2042"]);
        assert_eq!(ea.len(), 1);
        assert_eq!(ea[0].name, "Battlefield 2042");
        assert_eq!(ea[0].cover_url.as_deref(), Some("https://cdn.ea.com/bf2042.jpg"));

        let ubi_json = r#"{
            "data": {
                "viewer": {
                    "ownedGames": {
                        "nodes": [
                            {
                                "id": "u1",
                                "spaceId": "sp-acv",
                                "name": "Assassin's Creed® Valhalla",
                                "viewer": { "meta": { "ownedPlatformGroups": [{"type": "PC", "name": "PC"}] } }
                            },
                            {
                                "id": "u2",
                                "spaceId": "sp-ps",
                                "name": "Console Only",
                                "viewer": { "meta": { "ownedPlatformGroups": [{"type": "PS4", "name": "PlayStation 4"}] } }
                            }
                        ]
                    }
                }
            }
        }"#;
        let ubi = parse_ubisoft_graphql_json(ubi_json);
        assert_eq!(ubi.len(), 1);
        assert_eq!(ubi[0].id, "ubisoft:sp-acv");
        assert_eq!(ubi[0].name, "Assassin's Creed Valhalla");

        let ubi_rest = r#"[{"spaceId":"sp-fc6","name":"Far Cry® 6","boxartUrl":"https://cdn.ubi.com/fc6.jpg"}]"#;
        let ubi2 = parse_ubisoft_owned_rest_json(ubi_rest);
        assert_eq!(ubi2.len(), 1);
        assert_eq!(ubi2[0].id, "ubisoft:sp-fc6");
        assert_eq!(ubi2[0].name, "Far Cry 6");
        assert_eq!(ubi2[0].cover_url.as_deref(), Some("https://cdn.ubi.com/fc6.jpg"));

        let rsg_json = r#"{
            "accounts": [{
                "rockstarAccount": {
                    "name": "Hollopocran",
                    "gamesOwned": [
                        {"name": "gtav", "platform": "pc"},
                        {"name": "rdr2", "platform": "pcros"},
                        {"name": "rdr2", "platform": "ps4"}
                    ]
                }
            }]
        }"#;
        let rsg = parse_rockstar_profile_json(rsg_json);
        assert_eq!(rsg.len(), 2);
        assert_eq!(rsg[0].name, "Grand Theft Auto V");
        assert_eq!(rsg[1].name, "Red Dead Redemption 2");
    }

    #[test]
    fn dpapi_and_base64_roundtrip() {
        let secret = br#"{"refresh_token":"demo-token-123"}"#;
        let cipher = dpapi_protect(secret).expect("dpapi protect");
        assert_ne!(cipher, secret);
        let plain = dpapi_unprotect(&cipher).expect("dpapi unprotect");
        assert_eq!(plain, secret);
        assert_eq!(decode_base64_utf8("T2zDoSBWT05SWVg=").as_deref(), Some("Olá VONRYX"));
    }
}
