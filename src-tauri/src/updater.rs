//! Atualização inteligente e automática via `tauri-plugin-updater` (Ed25519 + GitHub Releases).
//!
//! Fluxo:
//! 1. Ao abrir o VONRYX (após 5s) e periodicamente a cada 15 minutos em segundo plano
//!    (e também após o fim de partidas se >= 10 min sem checar), consulta o `latest.json`
//!    sem exigir ação manual do usuário e sem nunca interferir durante uma captura ativa.
//! 2. Se uma nova versão foi publicada, baixa e valida a assinatura Ed25519 silenciosamente
//!    em segundo plano até ficar pronta (`state = "ready"`).
//! 3. O app NUNCA reinicia de surpresa: apresenta a atualização pronta (banner, barra superior
//!    e bandeja do sistema) para o usuário aceitar e reiniciar quando quiser.
//! 4. Se o usuário estiver monitorando um jogo:
//!    - Pode clicar em "Parar monitoramento e reiniciar": salva a sessão com segurança, limpa
//!      o OSD do RTSS, oculta o overlay, encerra o PresentMon standby (sem deixar locks),
//!      aplica o NSIS silencioso (`/S /UPDATE /R`) e reabre o VONRYX atualizado.
//!    - Ou pode agendar "Ao fechar o jogo" (`install_on_game_exit = true`): assim que a partida
//!      terminar e a sessão for salva, o VONRYX aplica a atualização e reinicia sozinho.

use crate::{capture, logger, overlay, store};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Atraso inicial após o boot antes da primeira verificação automática.
const STARTUP_CHECK_DELAY_SECS: u64 = 5;
/// Intervalo entre verificações automáticas em segundo plano (15 minutos).
const BACKGROUND_POLL_INTERVAL_SECS: i64 = 15 * 60;
/// Idade mínima da última checagem para verificar novamente logo após o fim de um jogo (10 minutos).
const POST_GAME_CHECK_MIN_AGE_SECS: i64 = 10 * 60;
/// Tick leve do observador em segundo plano (usa relógio de parede — detecta retorno de suspensão).
const WATCHER_TICK_SECS: u64 = 60;
/// Timeout HTTP das chamadas de checagem/download do atualizador.
const UPDATER_HTTP_TIMEOUT_SECS: u64 = 60;
/// Timeout curto para verificar se saiu uma release ainda mais recente logo antes de instalar.
const PRE_INSTALL_CHECK_TIMEOUT_SECS: u64 = 6;

const LAST_CHECK_FILE: &str = "last_update_check.txt";
const REOPEN_MARKER_FILE: &str = "reopen_after_update";

/// Consome o marcador de reabertura pós-atualização (garante que o app abra visível mesmo se antes estava em `--minimized`).
pub fn take_reopen_after_update() -> bool {
    let p = store::root().join(REOPEN_MARKER_FILE);
    if p.exists() {
        let _ = std::fs::remove_file(&p);
        return true;
    }
    false
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateStatus {
    /// "idle" | "checking" | "downloading" | "ready" | "installing" | "up_to_date" | "error"
    pub state: String,
    pub current_version: String,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub pct: u8,
    pub error: Option<String>,
    pub last_checked: Option<String>,
    /// Quando true, aplica automaticamente assim que a captura/jogo atual encerrar.
    pub install_on_game_exit: bool,
}

impl UpdateStatus {
    fn initial() -> Self {
        Self {
            state: "idle".to_string(),
            current_version: env!("CARGO_PKG_VERSION").to_string(),
            version: None,
            notes: None,
            downloaded: 0,
            total: None,
            pct: 0,
            error: None,
            last_checked: load_last_checked_iso(),
            install_on_game_exit: false,
        }
    }
}

struct Inner {
    status: UpdateStatus,
    pending: Option<(Update, Vec<u8>)>,
    busy: bool,
}

#[derive(Clone)]
pub struct UpdaterManager {
    inner: Arc<Mutex<Inner>>,
}

impl Default for UpdaterManager {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdaterManager {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                status: UpdateStatus::initial(),
                pending: None,
                busy: false,
            })),
        }
    }

    pub fn status(&self) -> UpdateStatus {
        self.inner.lock().unwrap().status.clone()
    }

    fn emit_status(&self, app: &AppHandle) {
        let st = self.status();
        let ready_ver = (st.state == "ready").then(|| st.version.clone()).flatten();
        crate::sync_tray_for_update(app, ready_ver.as_deref());
        let _ = app.emit("updater-status", st);
    }

    /// Inicia o observador contínuo em segundo plano:
    /// - Verifica 5s após abrir o app (sem cooldown longo bloqueando lançamentos recentes).
    /// - Verifica automaticamente a cada 15 minutos enquanto o app estiver aberto ou na bandeja.
    /// - Nunca checa nem baixa durante uma captura ativa de jogo.
    pub fn spawn_background_watcher(&self, app: AppHandle, cap: capture::Shared) {
        let mgr = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(STARTUP_CHECK_DELAY_SECS));

            // 1. Checagem imediata no boot (se não houver jogo sendo monitorado)
            if !cap.lock().unwrap().status().active {
                let mgr_boot = mgr.clone();
                let app_boot = app.clone();
                let cap_boot = cap.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = mgr_boot.check_and_download(&app_boot, &cap_boot, false).await;
                });
            }

            // 2. Loop leve em segundo plano: verifica periodicamente a cada 15 min (relógio de parede)
            loop {
                std::thread::sleep(Duration::from_secs(WATCHER_TICK_SECS));

                if cap.lock().unwrap().status().active {
                    continue;
                }
                {
                    let g = mgr.inner.lock().unwrap();
                    if g.busy || g.status.state == "installing" {
                        continue;
                    }
                }

                let now_epoch = chrono::Utc::now().timestamp();
                if !should_poll_now(now_epoch, load_last_checked_epoch(), BACKGROUND_POLL_INTERVAL_SECS) {
                    continue;
                }

                let mgr_tick = mgr.clone();
                let app_tick = app.clone();
                let cap_tick = cap.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = mgr_tick.check_and_download(&app_tick, &cap_tick, false).await;
                });
            }
        });
    }

    /// Verifica se existe atualização; se houver, baixa e valida a assinatura Ed25519 em segundo plano
    /// deixando-a pronta (`ready`) para o usuário aceitar e reiniciar.
    pub async fn check_and_download(
        &self,
        app: &AppHandle,
        cap: &capture::Shared,
        force: bool,
    ) -> UpdateStatus {
        let existing_ready_ver = {
            let mut g = self.inner.lock().unwrap();
            if g.status.state == "installing" || g.busy {
                return g.status.clone();
            }
            if !force && cap.lock().unwrap().status().active {
                return g.status.clone();
            }
            let prev_ver = g.pending.as_ref().map(|(u, _)| u.version.clone());
            g.busy = true;
            if prev_ver.is_none() {
                g.status.state = "checking".to_string();
                g.status.error = None;
            }
            prev_ver
        };
        if existing_ready_ver.is_none() {
            self.emit_status(app);
        }

        let result = self
            .run_check_and_download(app, force, existing_ready_ver.as_deref())
            .await;

        {
            let mut g = self.inner.lock().unwrap();
            g.busy = false;
            if let Err(err_msg) = result {
                logger::warn("UPDATER", format!("checagem falhou (force={force}): {err_msg}"));
                if g.pending.is_some() {
                    g.status.state = "ready".to_string();
                    g.status.error = if force { Some(err_msg) } else { None };
                } else if force {
                    g.status.state = "error".to_string();
                    g.status.error = Some(err_msg);
                } else {
                    // Em checagem silenciosa em segundo plano, não incomoda o usuário se estiver offline
                    g.status.state = "idle".to_string();
                    g.status.error = None;
                }
            }
        }
        self.emit_status(app);
        self.status()
    }

    /// Ativa ou cancela o agendamento "atualizar ao fechar o jogo".
    /// Se o jogo acabou de encerrar no momento do clique, já dispara a instalação limpa.
    pub fn set_install_on_game_exit(
        &self,
        app: &AppHandle,
        cap: &capture::Shared,
        ov: &overlay::OverlayManager,
        enabled: bool,
    ) -> UpdateStatus {
        let install_now = {
            let mut g = self.inner.lock().unwrap();
            if g.pending.is_none() || g.status.state != "ready" {
                g.status.install_on_game_exit = false;
                false
            } else {
                g.status.install_on_game_exit = enabled;
                g.status.error = None;
                if enabled && !cap.lock().unwrap().status().active {
                    g.status.state = "installing".to_string();
                    true
                } else {
                    false
                }
            }
        };
        self.emit_status(app);
        if install_now {
            self.spawn_deferred_install(app.clone(), cap.clone(), ov.clone(), 400);
        }
        self.status()
    }

    /// Chamado quando uma captura/jogo termina:
    /// 1. Se o usuário agendou "Ao fechar o jogo", aplica a atualização e reinicia automaticamente.
    /// 2. Caso contrário, se já faz >= 10 min desde a última verificação e não há update pronto,
    ///    verifica em segundo plano 8s depois para entregar qualquer release publicado durante a partida.
    pub fn on_capture_ended(
        &self,
        app: &AppHandle,
        cap: &capture::Shared,
        ov: &overlay::OverlayManager,
    ) {
        if cap.lock().unwrap().status().active {
            return;
        }
        let (should_install, should_check) = {
            let mut g = self.inner.lock().unwrap();
            if g.pending.is_some() && g.status.state == "ready" && g.status.install_on_game_exit {
                g.status.state = "installing".to_string();
                g.status.error = None;
                (true, false)
            } else if !g.busy && g.status.state != "installing" {
                let due = should_poll_now(
                    chrono::Utc::now().timestamp(),
                    load_last_checked_epoch(),
                    POST_GAME_CHECK_MIN_AGE_SECS,
                );
                (false, due)
            } else {
                (false, false)
            }
        };

        if should_install {
            self.emit_status(app);
            self.spawn_deferred_install(app.clone(), cap.clone(), ov.clone(), 1200);
        } else if should_check {
            let mgr = self.clone();
            let app_c = app.clone();
            let cap_c = cap.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(8));
                if cap_c.lock().unwrap().status().active {
                    return;
                }
                tauri::async_runtime::spawn(async move {
                    let _ = mgr.check_and_download(&app_c, &cap_c, false).await;
                });
            });
        }
    }

    fn spawn_deferred_install(
        &self,
        app: AppHandle,
        cap: capture::Shared,
        ov: overlay::OverlayManager,
        delay_ms: u64,
    ) {
        let mgr = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(delay_ms));
            if cap.lock().unwrap().status().active {
                // Outro jogo abriu no intervalo: volta para "ready" mantendo o agendamento intacto
                let mut g = mgr.inner.lock().unwrap();
                if g.pending.is_some() {
                    g.status.state = "ready".to_string();
                }
                drop(g);
                mgr.emit_status(&app);
                return;
            }
            tauri::async_runtime::block_on(async move {
                if let Err(e) = mgr.install_latest_and_restart(&app, &cap, &ov).await {
                    logger::warn("UPDATER", format!("falha na instalacao agendada: {e}"));
                }
            });
        });
    }

    fn build_updater(app: &AppHandle, timeout_secs: u64) -> Result<tauri_plugin_updater::Updater, String> {
        let builder = app
            .updater_builder()
            .timeout(Duration::from_secs(timeout_secs));
        let builder = builder
            .header("Cache-Control", "no-cache")
            .unwrap_or_else(|_| app.updater_builder().timeout(Duration::from_secs(timeout_secs)));
        builder
            .build()
            .map_err(|e| format!("Falha ao inicializar atualizador: {e}"))
    }

    async fn run_check_and_download(
        &self,
        app: &AppHandle,
        force: bool,
        existing_ready_ver: Option<&str>,
    ) -> Result<(), String> {
        let updater = Self::build_updater(app, UPDATER_HTTP_TIMEOUT_SECS)?;

        let now_epoch = chrono::Utc::now().timestamp();
        let now_iso = chrono::Local::now().to_rfc3339();
        save_last_checked(now_epoch, &now_iso);

        let check_res = updater.check().await;
        let maybe_update = match check_res {
            Ok(u) => u,
            Err(e) => {
                let raw = e.to_string();
                let low = raw.to_lowercase();
                if low.contains("404") || low.contains("not found") || low.contains("valid release json") {
                    if force && existing_ready_ver.is_none() {
                        let mut g = self.inner.lock().unwrap();
                        g.status.state = "up_to_date".to_string();
                        g.status.last_checked = Some(now_iso);
                        g.status.error = None;
                        return Ok(());
                    }
                    return Err("Nenhuma release publicada ainda".to_string());
                }
                return Err(format!("Não foi possível verificar atualizações: {raw}"));
            }
        };

        let Some(update) = maybe_update else {
            let mut g = self.inner.lock().unwrap();
            if g.pending.is_none() {
                g.status.state = "up_to_date".to_string();
                g.status.version = None;
                g.status.notes = None;
            }
            g.status.last_checked = Some(now_iso);
            g.status.error = None;
            return Ok(());
        };

        // Se já baixamos esta versão (ou uma ainda mais recente), apenas atualiza timestamp e mantém "ready"
        if !should_replace_pending(existing_ready_ver, &update.version) {
            let mut g = self.inner.lock().unwrap();
            g.status.state = "ready".to_string();
            g.status.last_checked = Some(now_iso);
            g.status.error = None;
            return Ok(());
        }

        self.download_and_store_update(app, update, &now_iso).await
    }

    async fn download_and_store_update(
        &self,
        app: &AppHandle,
        update: Update,
        now_iso: &str,
    ) -> Result<(), String> {
        let next_ver = update.version.clone();
        let next_notes = update.body.clone();
        logger::info("UPDATER", format!("nova versao detectada: {next_ver}; baixando em segundo plano"));
        {
            let mut g = self.inner.lock().unwrap();
            g.status.state = "downloading".to_string();
            g.status.version = Some(next_ver.clone());
            g.status.notes = next_notes.clone();
            g.status.downloaded = 0;
            g.status.total = None;
            g.status.pct = 0;
            g.status.last_checked = Some(now_iso.to_string());
            g.status.error = None;
        }
        self.emit_status(app);

        let mgr_cb = self.clone();
        let app_cb = app.clone();
        let downloaded_acc = Arc::new(Mutex::new((0u64, Instant::now() - Duration::from_secs(1), 0u8)));
        let acc_cb = downloaded_acc.clone();

        let bytes = update
            .download(
                move |chunk_len, content_len| {
                    let mut acc = acc_cb.lock().unwrap();
                    acc.0 = acc.0.saturating_add(chunk_len as u64);
                    let pct = content_len
                        .filter(|&t| t > 0)
                        .map(|t| ((acc.0 as f64 / t as f64) * 100.0).round().clamp(0.0, 100.0) as u8)
                        .unwrap_or(0);
                    let should_emit =
                        acc.1.elapsed() >= Duration::from_millis(160) || pct >= acc.2.saturating_add(3);
                    if should_emit {
                        acc.1 = Instant::now();
                        acc.2 = pct;
                        let total_dl = acc.0;
                        drop(acc);
                        {
                            let mut g = mgr_cb.inner.lock().unwrap();
                            g.status.downloaded = total_dl;
                            g.status.total = content_len;
                            g.status.pct = pct;
                        }
                        mgr_cb.emit_status(&app_cb);
                    }
                },
                || {},
            )
            .await
            .map_err(|e| format!("Falha ao baixar atualização v{next_ver}: {e}"))?;

        logger::info(
            "UPDATER",
            format!("atualizacao {next_ver} baixada e verificada ({} bytes); pronta para aceitacao", bytes.len()),
        );
        {
            let mut g = self.inner.lock().unwrap();
            let sz = bytes.len() as u64;
            g.status.state = "ready".to_string();
            g.status.version = Some(next_ver);
            g.status.notes = next_notes;
            g.status.downloaded = sz;
            g.status.total = Some(sz);
            g.status.pct = 100;
            g.status.last_checked = Some(now_iso.to_string());
            g.status.error = None;
            g.pending = Some((update, bytes));
        }
        Ok(())
    }

    /// Garante antes de reiniciar que não existe uma release ainda mais recente publicada
    /// depois que a atualização atual entrou em cache (`g.pending`). Se estiver offline,
    /// segue normalmente com a versão já baixada e verificada.
    async fn ensure_latest_before_install(&self, app: &AppHandle) -> Result<(), String> {
        let existing_ver = {
            let mut g = self.inner.lock().unwrap();
            if g.pending.is_none() && g.status.state == "installing" {
                return Ok(());
            }
            if g.busy {
                if g.status.state == "downloading" {
                    return Err("Aguarde o download da atualização mais recente concluir".to_string());
                }
                return Ok(());
            }
            let Some(ver) = g.pending.as_ref().map(|(u, _)| u.version.clone()) else {
                return Err("Nenhuma atualização baixada pronta para instalar".to_string());
            };
            g.busy = true;
            ver
        };

        let check_updater = match Self::build_updater(app, PRE_INSTALL_CHECK_TIMEOUT_SECS) {
            Ok(u) => u,
            Err(e) => {
                logger::warn("UPDATER", format!("checagem pre-instalacao indisponivel; seguindo com v{existing_ver}: {e}"));
                self.inner.lock().unwrap().busy = false;
                return Ok(());
            }
        };

        let now_epoch = chrono::Utc::now().timestamp();
        let now_iso = chrono::Local::now().to_rfc3339();
        save_last_checked(now_epoch, &now_iso);

        let newer_candidate = match check_updater.check().await {
            Ok(Some(candidate)) if should_replace_pending(Some(&existing_ver), &candidate.version) => {
                Some(candidate.version)
            }
            Ok(_) => None,
            Err(e) => {
                logger::warn(
                    "UPDATER",
                    format!("checagem pre-instalacao falhou (offline?); mantendo v{existing_ver}: {e}"),
                );
                None
            }
        };

        if let Some(newer_ver) = newer_candidate {
            logger::info(
                "UPDATER",
                format!("versao mais recente {newer_ver} publicada antes de instalar {existing_ver}; atualizando direto para {newer_ver}"),
            );
            let dl_res = async {
                let full_updater = Self::build_updater(app, UPDATER_HTTP_TIMEOUT_SECS)?;
                let fresh = full_updater
                    .check()
                    .await
                    .map_err(|e| format!("Não foi possível buscar v{newer_ver}: {e}"))?;
                match fresh {
                    Some(u) if should_replace_pending(Some(&existing_ver), &u.version) => {
                        self.download_and_store_update(app, u, &now_iso).await
                    }
                    _ => Ok(()),
                }
            }
            .await;

            if let Err(err_msg) = dl_res {
                logger::warn("UPDATER", format!("falha ao baixar v{newer_ver} antes de instalar: {err_msg}"));
                {
                    let mut g = self.inner.lock().unwrap();
                    g.busy = false;
                    if g.pending.is_some() {
                        g.status.state = "ready".to_string();
                    }
                    g.status.error = Some(err_msg.clone());
                    g.status.install_on_game_exit = false;
                }
                self.emit_status(app);
                return Err(err_msg);
            }
        }

        self.inner.lock().unwrap().busy = false;
        Ok(())
    }

    /// Verifica rapidamente se saiu uma versão ainda mais recente no `latest.json` (baixando direto
    /// se houver) e então instala e reinicia o VONRYX.
    pub async fn install_latest_and_restart(
        &self,
        app: &AppHandle,
        cap: &capture::Shared,
        ov: &overlay::OverlayManager,
    ) -> Result<(), String> {
        self.ensure_latest_before_install(app).await?;
        let mgr = self.clone();
        let app_c = app.clone();
        let cap_c = cap.clone();
        let ov_c = ov.clone();
        tauri::async_runtime::spawn_blocking(move || mgr.install_and_restart(&app_c, &cap_c, &ov_c))
            .await
            .map_err(|e| e.to_string())?
    }

    /// Para qualquer monitoramento ativo com segurança (salvando a sessão), limpa RTSS/overlay,
    /// encerra o PresentMon standby e aplica a atualização já baixada reiniciando o VONRYX.
    pub fn install_and_restart(
        &self,
        app: &AppHandle,
        cap: &capture::Shared,
        ov: &overlay::OverlayManager,
    ) -> Result<(), String> {
        let (update, bytes) = {
            let mut g = self.inner.lock().unwrap();
            if g.pending.is_none() && g.status.state == "installing" {
                return Ok(());
            }
            let Some(p) = g.pending.take() else {
                return Err("Nenhuma atualização baixada pronta para instalar".to_string());
            };
            g.status.state = "installing".to_string();
            g.status.error = None;
            g.status.install_on_game_exit = false;
            p
        };
        self.emit_status(app);

        // 1. Encerra captura em andamento (salvando a sessão), desliga PresentMon standby e pausa o monitor
        let (session_res, cap_st) = capture::stop_and_shutdown(cap);
        if let Some(res) = session_res {
            match res {
                Ok(s) => {
                    logger::info(
                        "UPDATER",
                        format!(
                            "sessao salva antes da atualizacao: {} avg={:.1}fps dur={:.0}s",
                            s.game_name, s.metrics.avg_fps, s.metrics.duration_s
                        ),
                    );
                    let _ = app.emit("session-saved", s);
                }
                Err(e) => {
                    logger::warn("UPDATER", format!("captura encerrada sem salvar sessao: {e}"));
                }
            }
        }
        let _ = app.emit("capture-status", cap_st);

        // 2. Limpa OSD do RTSS e oculta o overlay para não disputar handles/WebView2
        ov.shutdown_for_update(app);

        // 3. Pequena pausa para a UI pintar "Instalando atualização..." e arquivos fecharem
        std::thread::sleep(Duration::from_millis(250));

        // 4. Sempre marca reabertura visível porque o usuário aceitou instalar e reiniciar
        let _ = std::fs::write(store::root().join(REOPEN_MARKER_FILE), b"1");
        logger::info(
            "UPDATER",
            format!("aplicando atualizacao {} e reiniciando o VONRYX", update.version),
        );

        // 5. Passa referência `&bytes` para que, em caso de erro (ex.: UAC cancelado), a atualização
        //    continue pronta em memória e o usuário possa tentar novamente sem baixar de novo.
        if let Err(e) = update.install(&bytes) {
            let _ = std::fs::remove_file(store::root().join(REOPEN_MARKER_FILE));
            capture::resume_monitor(cap);
            let msg = format!("Falha ao instalar atualização: {e}");
            logger::error("UPDATER", msg.clone());
            {
                let mut g = self.inner.lock().unwrap();
                g.pending = Some((update, bytes));
                g.status.state = "ready".to_string();
                g.status.error = Some(msg.clone());
            }
            self.emit_status(app);
            return Err(msg);
        }

        // No Windows NSIS, `update.install` já chama `std::process::exit(0)` após iniciar o instalador.
        // Em outras plataformas, reinicia explicitamente.
        app.restart();
    }
}

fn should_replace_pending(existing_ver: Option<&str>, candidate_ver: &str) -> bool {
    let Some(existing) = existing_ver else {
        return true;
    };
    match (
        semver::Version::parse(existing.trim().trim_start_matches('v')),
        semver::Version::parse(candidate_ver.trim().trim_start_matches('v')),
    ) {
        (Ok(cur), Ok(next)) => next > cur,
        _ => existing != candidate_ver,
    }
}

fn should_poll_now(now_epoch: i64, last_epoch: Option<i64>, interval_secs: i64) -> bool {
    match last_epoch {
        Some(prev) => now_epoch.saturating_sub(prev) >= interval_secs,
        None => true,
    }
}

fn last_check_path() -> std::path::PathBuf {
    store::root().join(LAST_CHECK_FILE)
}

fn load_last_checked_parts() -> Option<(i64, String)> {
    let raw = std::fs::read_to_string(last_check_path()).ok()?;
    let mut lines = raw.lines();
    let epoch = lines.next()?.trim().parse::<i64>().ok()?;
    let iso = lines.next().unwrap_or("").trim().to_string();
    Some((epoch, iso))
}

fn load_last_checked_epoch() -> Option<i64> {
    load_last_checked_parts().map(|(e, _)| e)
}

fn load_last_checked_iso() -> Option<String> {
    load_last_checked_parts()
        .map(|(_, iso)| iso)
        .filter(|s| !s.is_empty())
}

fn save_last_checked(epoch: i64, iso: &str) {
    let _ = std::fs::write(last_check_path(), format!("{epoch}\n{iso}\n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_poll_respects_fifteen_minute_interval() {
        assert!(should_poll_now(100_000, None, BACKGROUND_POLL_INTERVAL_SECS));
        assert!(!should_poll_now(
            100_000,
            Some(100_000 - 300),
            BACKGROUND_POLL_INTERVAL_SECS
        ));
        assert!(!should_poll_now(
            100_000,
            Some(100_000 - BACKGROUND_POLL_INTERVAL_SECS + 1),
            BACKGROUND_POLL_INTERVAL_SECS
        ));
        assert!(should_poll_now(
            100_000,
            Some(100_000 - BACKGROUND_POLL_INTERVAL_SECS),
            BACKGROUND_POLL_INTERVAL_SECS
        ));
    }

    #[test]
    fn post_game_check_respects_ten_minute_threshold() {
        assert!(should_poll_now(100_000, None, POST_GAME_CHECK_MIN_AGE_SECS));
        assert!(!should_poll_now(
            100_000,
            Some(100_000 - POST_GAME_CHECK_MIN_AGE_SECS + 1),
            POST_GAME_CHECK_MIN_AGE_SECS
        ));
        assert!(should_poll_now(
            100_000,
            Some(100_000 - POST_GAME_CHECK_MIN_AGE_SECS),
            POST_GAME_CHECK_MIN_AGE_SECS
        ));
    }

    #[test]
    fn initial_status_starts_idle_without_deferred_install() {
        let mgr = UpdaterManager::new();
        let st = mgr.status();
        assert_eq!(st.state, "idle");
        assert!(!st.install_on_game_exit);
        assert_eq!(st.current_version, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn should_replace_pending_jumps_to_newest_and_blocks_downgrade() {
        assert!(should_replace_pending(None, "0.3.2-38"));
        assert!(!should_replace_pending(Some("0.3.2-38"), "0.3.2-38"));
        assert!(should_replace_pending(Some("0.3.2-38"), "0.3.2-41"));
        assert!(should_replace_pending(Some("0.3.2-9"), "0.3.2-10"));
        assert!(!should_replace_pending(Some("0.3.2-41"), "0.3.2-39"));
        assert!(should_replace_pending(Some("0.3.2-41"), "0.3.2"));
        assert!(should_replace_pending(Some("0.3.2-41"), "0.4.0-1"));
    }
}
