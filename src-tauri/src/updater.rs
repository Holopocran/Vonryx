//! Atualização automática via `tauri-plugin-updater` (assinatura Ed25519 + GitHub Releases).
//!
//! Fluxo:
//! 1. Ao abrir o app (após 6s), verifica em segundo plano se já passaram >= 6h desde a última checagem
//!    e se não há captura ativa de jogo (evita spam no GitHub e nunca interfere em gameplay).
//! 2. Se houver nova versão, baixa automaticamente em segundo plano (validando assinatura Ed25519).
//! 3. Assim que o download termina — se nenhum jogo estiver sendo medido — aplica a atualização
//!    automaticamente (NSIS silencioso `/S /UPDATE /R`) e reinicia o VONRYX sozinho.
//!    Se houver uma partida em andamento, aguarda o encerramento da captura para aplicar sem atrapalhar.

use crate::{capture, logger, store};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Intervalo mínimo entre checagens automáticas em segundo plano (6 horas).
const AUTO_CHECK_COOLDOWN_SECS: i64 = 6 * 60 * 60;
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
        let _ = app.emit("updater-status", st);
    }

    /// Agenda verificação automática única após o boot (respeitando cooldown de 6h e nunca durante captura).
    pub fn spawn_startup_check(&self, app: AppHandle, cap: capture::Shared) {
        let mgr = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(6));
            if cap.lock().unwrap().status().active {
                return;
            }
            if !should_auto_check(chrono::Utc::now().timestamp(), load_last_checked_epoch()) {
                return;
            }
            tauri::async_runtime::spawn(async move {
                let _ = mgr.check_and_download(&app, &cap, false).await;
            });
        });
    }

    /// Verifica se existe atualização; se houver, baixa automaticamente em segundo plano e deixa pronta para reiniciar.
    pub async fn check_and_download(
        &self,
        app: &AppHandle,
        cap: &capture::Shared,
        force: bool,
    ) -> UpdateStatus {
        {
            let mut g = self.inner.lock().unwrap();
            // Se já existe atualização baixada e pronta para instalar, apenas retorna o estado atual
            if g.pending.is_some() && g.status.state == "ready" {
                return g.status.clone();
            }
            if g.busy {
                return g.status.clone();
            }
            if !force && cap.lock().unwrap().status().active {
                return g.status.clone();
            }
            g.busy = true;
            g.status.state = "checking".to_string();
            g.status.error = None;
        }
        self.emit_status(app);

        let result = self.run_check_and_download(app, force).await;

        let should_auto_install = {
            let mut g = self.inner.lock().unwrap();
            g.busy = false;
            if let Err(err_msg) = result {
                logger::warn("UPDATER", format!("checagem falhou (force={force}): {err_msg}"));
                if force {
                    g.status.state = "error".to_string();
                    g.status.error = Some(err_msg);
                } else {
                    // Em checagem silenciosa em segundo plano, não incomoda o usuário se estiver offline
                    // ou se ainda não houver release publicado no GitHub.
                    g.status.state = "idle".to_string();
                    g.status.error = None;
                }
                false
            } else if g.pending.is_some() && !cap.lock().unwrap().status().active {
                g.status.state = "installing".to_string();
                true
            } else {
                false
            }
        };
        self.emit_status(app);
        let st = self.status();
        if should_auto_install {
            self.spawn_auto_install(app.clone(), cap.clone());
        }
        st
    }

    /// Dispara a instalação silenciosa automática após um breve atraso (1,5s) para a UI exibir o aviso.
    /// Se uma captura de jogo começar nesse intervalo, adia para o final da sessão.
    fn spawn_auto_install(&self, app: AppHandle, cap: capture::Shared) {
        let mgr = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            if cap.lock().unwrap().status().active {
                let mut g = mgr.inner.lock().unwrap();
                if g.pending.is_some() {
                    g.status.state = "ready".to_string();
                }
                drop(g);
                mgr.emit_status(&app);
                return;
            }
            let _ = mgr.install_and_restart(&app, &cap);
        });
    }

    /// Se houver atualização adiada durante uma captura de jogo, aplica automaticamente assim que a captura encerrar.
    pub fn try_install_deferred(&self, app: &AppHandle, cap: &capture::Shared) {
        if cap.lock().unwrap().status().active {
            return;
        }
        let should_install = {
            let mut g = self.inner.lock().unwrap();
            if g.pending.is_some() && g.status.state == "ready" {
                g.status.state = "installing".to_string();
                true
            } else {
                false
            }
        };
        if should_install {
            self.emit_status(app);
            self.spawn_auto_install(app.clone(), cap.clone());
        }
    }

    async fn run_check_and_download(&self, app: &AppHandle, force: bool) -> Result<(), String> {
        let updater = app
            .updater()
            .map_err(|e| format!("Falha ao inicializar atualizador: {e}"))?;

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
                    if force {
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
            g.status.state = "up_to_date".to_string();
            g.status.version = None;
            g.status.notes = None;
            g.status.last_checked = Some(now_iso);
            g.status.error = None;
            return Ok(());
        };

        let next_ver = update.version.clone();
        let next_notes = update.body.clone();
        {
            let mut g = self.inner.lock().unwrap();
            g.status.state = "downloading".to_string();
            g.status.version = Some(next_ver.clone());
            g.status.notes = next_notes.clone();
            g.status.downloaded = 0;
            g.status.total = None;
            g.status.pct = 0;
            g.status.last_checked = Some(now_iso.clone());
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
                    let should_emit = acc.1.elapsed() >= Duration::from_millis(160) || pct >= acc.2.saturating_add(3);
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

        {
            let mut g = self.inner.lock().unwrap();
            let sz = bytes.len() as u64;
            g.status.state = "ready".to_string();
            g.status.version = Some(next_ver);
            g.status.notes = next_notes;
            g.status.downloaded = sz;
            g.status.total = Some(sz);
            g.status.pct = 100;
            g.status.last_checked = Some(now_iso);
            g.status.error = None;
            g.pending = Some((update, bytes));
        }
        Ok(())
    }

    /// Instala a atualização já baixada (NSIS passivo) e reinicia o VONRYX.
    pub fn install_and_restart(&self, app: &AppHandle, cap: &capture::Shared) -> Result<(), String> {
        let pending = {
            let mut g = self.inner.lock().unwrap();
            let Some(p) = g.pending.take() else {
                return Err("Nenhuma atualização baixada pronta para instalar".to_string());
            };
            g.status.state = "installing".to_string();
            p
        };
        self.emit_status(app);

        // Encerra qualquer captura PresentMon limpa antes do instalador substituir os binários
        capture::shutdown(cap);

        // Se a janela principal estava aberta, garante que o app reabra visível após o instalador reiniciar
        let main_visible = app
            .get_webview_window("main")
            .and_then(|w| w.is_visible().ok())
            .unwrap_or(true);
        if main_visible {
            let _ = std::fs::write(store::root().join(REOPEN_MARKER_FILE), b"1");
        }
        logger::info("UPDATER", format!("iniciando instalacao da versao {} (main_visible={main_visible})", pending.0.version));

        let (update, bytes) = pending;
        if let Err(e) = update.install(bytes) {
            let _ = std::fs::remove_file(store::root().join(REOPEN_MARKER_FILE));
            let msg = format!("Falha ao instalar atualização: {e}");
            let mut g = self.inner.lock().unwrap();
            g.status.state = "error".to_string();
            g.status.error = Some(msg.clone());
            drop(g);
            self.emit_status(app);
            return Err(msg);
        }

        // No Windows NSIS (installMode: passive), o instalador costuma encerrar/reabrir o app;
        // se ainda chegarmos aqui, reinicia explicitamente.
        app.restart();
    }
}

fn should_auto_check(now_epoch: i64, last_epoch: Option<i64>) -> bool {
    match last_epoch {
        Some(prev) => now_epoch.saturating_sub(prev) >= AUTO_CHECK_COOLDOWN_SECS,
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
    fn auto_check_respects_six_hour_cooldown() {
        assert!(should_auto_check(100_000, None));
        assert!(!should_auto_check(100_000, Some(100_000 - 3600)));
        assert!(!should_auto_check(100_000, Some(100_000 - AUTO_CHECK_COOLDOWN_SECS + 1)));
        assert!(should_auto_check(100_000, Some(100_000 - AUTO_CHECK_COOLDOWN_SECS)));
    }
}
