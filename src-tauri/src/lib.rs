mod capture;
mod console_pad;
mod diagnostics;
mod emulators;
mod game_optimizer;
mod games;
mod hw_sensors;
mod library_sync;
mod logger;
mod metadata;
mod metrics;
mod overlay;
mod report;
mod shared_mem;
mod single_instance;
mod sqlite_ro;
mod store;
mod store_connectors;
mod telemetry;
mod tweaks;
mod updater;
mod win_elevate;

use std::process::Command;
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

const AUTOSTART_RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const AUTOSTART_VALUE_NAME: &str = "VONRYX";

/// Formata a versão interna SemVer (`0.3.2-1`) como `v0.3.2(001)` para rastreamento em `vonryx.log`.
/// Na UI e no site, o número de build é ocultado e exibe apenas `v0.3.2`.
pub fn format_internal_build(ver: &str) -> String {
    let clean = ver.trim().trim_start_matches(['v', 'V']);
    if let Some((base, pre)) = clean.split_once('-') {
        if let Ok(n) = pre.parse::<u32>() {
            return format!("v{base}({n:03})");
        }
    }
    format!("v{clean}")
}

struct AppState {
    games: Arc<Mutex<Vec<games::Game>>>,
    capture: capture::Shared,
    overlay: overlay::OverlayManager,
    updater: updater::UpdaterManager,
    console_pad: console_pad::ConsolePadManager,
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn run_diagnosis() -> Result<diagnostics::Diagnosis, String> {
    logger::info("DIAG", "iniciando diagnostico completo do PC");
    blocking(|| {
        let res = diagnostics::run();
        match res {
            Ok(d) => {
                let gpu = d
                    .hardware
                    .gpus
                    .first()
                    .map(|g| format!("{} ({}MB)", g.name, g.vram_mb))
                    .unwrap_or_else(|| "desconhecida".into());
                logger::info(
                    "DIAG",
                    format!(
                        "concluido score={} gpu={} ram={:.0}GB",
                        d.score, gpu, d.hardware.ram.total_gb
                    ),
                );
                store::save_diagnosis(&d)?;
                Ok(d)
            }
            Err(e) => {
                logger::error("DIAG", format!("falha no diagnostico: {e}"));
                Err(e)
            }
        }
    })
    .await
}

#[tauri::command]
fn get_diagnosis() -> Option<diagnostics::Diagnosis> {
    store::load_diagnosis()
}

#[tauri::command]
fn list_applied_tweaks() -> Vec<tweaks::TweakBackup> {
    tweaks::list_applied()
}

#[tauri::command]
async fn apply_tweak(id: String) -> Result<tweaks::TweakOutcome, String> {
    blocking(move || tweaks::apply_tweak(&id)).await
}

#[tauri::command]
async fn apply_all_safe_tweaks() -> Result<tweaks::TweakOutcome, String> {
    blocking(tweaks::apply_all_safe).await
}

#[tauri::command]
async fn revert_tweak(id: String) -> Result<tweaks::TweakOutcome, String> {
    blocking(move || tweaks::revert_tweak(&id)).await
}

#[tauri::command]
async fn revert_all_tweaks() -> Result<tweaks::TweakOutcome, String> {
    blocking(tweaks::revert_all).await
}

#[tauri::command]
fn list_optimized_games() -> Vec<String> {
    game_optimizer::list_optimized_game_ids()
}

#[tauri::command]
fn list_optimized_profiles() -> std::collections::BTreeMap<String, game_optimizer::OptimizedGameProfile> {
    game_optimizer::list_optimized_profiles()
}

#[tauri::command]
async fn get_game_optimization(
    state: State<'_, AppState>,
    game_id: String,
    preset: String,
) -> Result<game_optimizer::GameOptimizationPlan, String> {
    let shared = state.games.clone();
    blocking(move || {
        let mut list = shared.lock().unwrap().clone();
        if list.is_empty() {
            list = games::detect_all();
        }
        let game = list
            .into_iter()
            .find(|g| g.id == game_id)
            .ok_or("Jogo não encontrado")?;
        let sessions: Vec<store::Session> = store::load_sessions()
            .into_iter()
            .filter(|s| s.game_id == game.id)
            .collect();
        Ok(game_optimizer::get_plan(&game, &preset, &sessions))
    })
    .await
}

#[tauri::command]
async fn apply_game_optimization(
    state: State<'_, AppState>,
    game_id: String,
    preset: String,
) -> Result<game_optimizer::GameOptimizeOutcome, String> {
    let shared = state.games.clone();
    blocking(move || {
        let mut list = shared.lock().unwrap().clone();
        if list.is_empty() {
            list = games::detect_all();
        }
        let game = list
            .into_iter()
            .find(|g| g.id == game_id)
            .ok_or("Jogo não encontrado")?;
        let sessions: Vec<store::Session> = store::load_sessions()
            .into_iter()
            .filter(|s| s.game_id == game.id)
            .collect();
        game_optimizer::apply_optimization(&game, &preset, &sessions)
    })
    .await
}

#[tauri::command]
async fn revert_game_optimization(
    state: State<'_, AppState>,
    game_id: String,
    preset: String,
) -> Result<game_optimizer::GameOptimizeOutcome, String> {
    let shared = state.games.clone();
    blocking(move || {
        let mut list = shared.lock().unwrap().clone();
        if list.is_empty() {
            list = games::detect_all();
        }
        let game = list
            .into_iter()
            .find(|g| g.id == game_id)
            .ok_or("Jogo não encontrado")?;
        let sessions: Vec<store::Session> = store::load_sessions()
            .into_iter()
            .filter(|s| s.game_id == game.id)
            .collect();
        game_optimizer::revert_optimization(&game, &preset, &sessions)
    })
    .await
}

fn spawn_enrich_metadata(app: AppHandle, shared: Arc<Mutex<Vec<games::Game>>>) {
    std::thread::spawn(move || {
        let mut snapshot = shared.lock().unwrap().clone();
        if snapshot.is_empty() {
            return;
        }
        metadata::enrich_missing(&mut snapshot, |_| {
            let mut cur = shared.lock().unwrap();
            metadata::apply_cached(&mut cur);
            let updated = cur.clone();
            drop(cur);
            let _ = app.emit("games-updated", updated);
        });
    });
}

#[tauri::command]
async fn list_games(
    app: AppHandle,
    state: State<'_, AppState>,
    refresh: bool,
) -> Result<Vec<games::Game>, String> {
    let shared = state.games.clone();
    let list = blocking(move || {
        let mut g = shared.lock().unwrap();
        if refresh || g.is_empty() {
            *g = games::detect_all();
        }
        Ok(g.clone())
    })
    .await?;
    if refresh {
        spawn_enrich_metadata(app, state.games.clone());
    }
    Ok(list)
}

#[repr(C)]
struct OpenFileNameW {
    l_struct_size: u32,
    hwnd_owner: isize,
    h_instance: isize,
    lpstr_filter: *const u16,
    lpstr_custom_filter: *mut u16,
    n_max_cust_filter: u32,
    n_filter_index: u32,
    lpstr_file: *mut u16,
    n_max_file: u32,
    lpstr_file_title: *mut u16,
    n_max_file_title: u32,
    lpstr_initial_dir: *const u16,
    lpstr_title: *const u16,
    flags: u32,
    n_file_offset: u16,
    n_file_extension: u16,
    lpstr_def_ext: *const u16,
    l_cust_data: isize,
    lpfn_hook: isize,
    lp_template_name: *const u16,
    pv_reserved: *mut std::ffi::c_void,
    dw_reserved: u32,
    flags_ex: u32,
}

struct ComStaGuard(bool);
impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.0 {
            #[link(name = "ole32")]
            unsafe extern "system" {
                fn CoUninitialize();
            }
            unsafe { CoUninitialize() };
        }
    }
}

fn pick_game_exe_sta(hwnd: isize) -> Result<Option<String>, String> {
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(pv_reserved: *mut std::ffi::c_void, dw_coinit: u32) -> i32;
    }
    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
        fn CommDlgExtendedError() -> u32;
    }
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const OFN_EXPLORER: u32 = 0x0008_0000;

    let hr = unsafe { CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let _com = ComStaGuard(hr >= 0);

    let filter: Vec<u16> = "Executáveis de jogos (*.exe)\0*.exe\0Todos os arquivos (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "Selecionar executável do jogo\0".encode_utf16().collect();
    let mut buf = vec![0u16; 4096];

    let mut ofn = OpenFileNameW {
        l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        hwnd_owner: hwnd,
        h_instance: 0,
        lpstr_filter: filter.as_ptr(),
        lpstr_custom_filter: std::ptr::null_mut(),
        n_max_cust_filter: 0,
        n_filter_index: 1,
        lpstr_file: buf.as_mut_ptr(),
        n_max_file: buf.len() as u32,
        lpstr_file_title: std::ptr::null_mut(),
        n_max_file_title: 0,
        lpstr_initial_dir: std::ptr::null(),
        lpstr_title: title.as_ptr(),
        flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        n_file_offset: 0,
        n_file_extension: 0,
        lpstr_def_ext: std::ptr::null(),
        l_cust_data: 0,
        lpfn_hook: 0,
        lp_template_name: std::ptr::null(),
        pv_reserved: std::ptr::null_mut(),
        dw_reserved: 0,
        flags_ex: 0,
    };
    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok == 0 {
        let err = unsafe { CommDlgExtendedError() };
        if err != 0 {
            logger::error("DIALOG", format!("GetOpenFileNameW falhou: CommDlgExtendedError=0x{err:04X}"));
            return Err(format!("Não foi possível abrir o seletor de arquivos (erro 0x{err:04X})"));
        }
        return Ok(None);
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Ok(Some(String::from_utf16_lossy(&buf[..end])))
}

#[repr(C)]
struct BrowseInfoW {
    hwnd_owner: isize,
    pidl_root: *const std::ffi::c_void,
    psz_display_name: *mut u16,
    lpsz_title: *const u16,
    ul_flags: u32,
    lpfn: isize,
    l_param: isize,
    i_image: i32,
}

fn pick_folder_sta(hwnd: isize) -> Result<Option<String>, String> {
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(pv_reserved: *mut std::ffi::c_void, dw_coinit: u32) -> i32;
        fn CoTaskMemFree(pv: *mut std::ffi::c_void);
    }
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHBrowseForFolderW(lpbi: *mut BrowseInfoW) -> *mut std::ffi::c_void;
        fn SHGetPathFromIDListW(pidl: *const std::ffi::c_void, psz_path: *mut u16) -> i32;
    }
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    const BIF_RETURNONLYFSDIRS: u32 = 0x0001;
    const BIF_EDITBOX: u32 = 0x0010;
    const BIF_NEWDIALOGSTYLE: u32 = 0x0040;

    let hr = unsafe { CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let _com = ComStaGuard(hr >= 0);

    let title: Vec<u16> = "Selecionar pasta de jogos ou emuladores\0".encode_utf16().collect();
    let mut display = vec![0u16; 260];
    let mut bi = BrowseInfoW {
        hwnd_owner: hwnd,
        pidl_root: std::ptr::null(),
        psz_display_name: display.as_mut_ptr(),
        lpsz_title: title.as_ptr(),
        ul_flags: BIF_RETURNONLYFSDIRS | BIF_EDITBOX | BIF_NEWDIALOGSTYLE,
        lpfn: 0,
        l_param: 0,
        i_image: 0,
    };
    let pidl = unsafe { SHBrowseForFolderW(&mut bi) };
    if pidl.is_null() {
        return Ok(None);
    }
    let mut path_buf = vec![0u16; 4096];
    let ok = unsafe { SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) };
    unsafe { CoTaskMemFree(pidl) };
    if ok == 0 {
        return Ok(None);
    }
    let end = path_buf.iter().position(|&c| c == 0).unwrap_or(path_buf.len());
    let s = String::from_utf16_lossy(&path_buf[..end]).trim().to_string();
    Ok((!s.is_empty()).then_some(s))
}

#[tauri::command]
async fn pick_folder(window: tauri::WebviewWindow) -> Result<Option<String>, String> {
    let hwnd = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    blocking(move || {
        std::thread::spawn(move || pick_folder_sta(hwnd))
            .join()
            .map_err(|_| "Falha ao abrir seletor de pasta".to_string())?
    })
    .await
}

#[tauri::command]
async fn pick_game_exe(window: tauri::WebviewWindow) -> Result<Option<String>, String> {
    let hwnd = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    blocking(move || {
        // Usa thread dedicada com COM STA limpa para nunca colidir com threads MTA do WMI no pool do Tokio
        std::thread::spawn(move || pick_game_exe_sta(hwnd))
            .join()
            .map_err(|_| "Falha ao abrir seletor de arquivos".to_string())?
    })
    .await
}

#[tauri::command]
async fn add_custom_game(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    path: String,
) -> Result<Vec<games::Game>, String> {
    let shared = state.games.clone();
    let refreshed = blocking(move || {
        let game = games::build_custom_game(&name, &path)?;
        store::add_custom_game(game)?;
        let refreshed = games::detect_all();
        *shared.lock().unwrap() = refreshed.clone();
        Ok(refreshed)
    })
    .await?;
    spawn_enrich_metadata(app, state.games.clone());
    Ok(refreshed)
}

#[derive(serde::Serialize)]
struct RefreshMetadataResult {
    updated: usize,
    total: usize,
    missing: usize,
    games: Vec<games::Game>,
}

#[tauri::command]
async fn refresh_metadata(
    app: AppHandle,
    state: State<'_, AppState>,
    force: bool,
) -> Result<RefreshMetadataResult, String> {
    let shared = state.games.clone();
    let app_c = app.clone();
    blocking(move || {
        let mut snapshot = {
            let mut cur = shared.lock().unwrap();
            if cur.is_empty() {
                *cur = games::detect_all();
            }
            cur.clone()
        };
        let summary = metadata::enrich_with_options(&mut snapshot, force, |_| {
            let mut cur = shared.lock().unwrap();
            metadata::apply_cached(&mut cur);
            let updated = cur.clone();
            drop(cur);
            let _ = app_c.emit("games-updated", updated);
        });
        let final_list = {
            let mut cur = shared.lock().unwrap();
            metadata::apply_cached(&mut cur);
            cur.clone()
        };
        let _ = app_c.emit("games-updated", final_list.clone());
        Ok(RefreshMetadataResult {
            updated: summary.updated,
            total: summary.total,
            missing: summary.missing,
            games: final_list,
        })
    })
    .await
}

#[tauri::command]
async fn search_game_metadata(query: String) -> Result<Vec<metadata::MetadataCandidate>, String> {
    blocking(move || Ok(metadata::search_candidates(&query))).await
}

#[tauri::command]
async fn apply_game_metadata(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    meta: metadata::GameMetadata,
) -> Result<Vec<games::Game>, String> {
    let shared = state.games.clone();
    let refreshed = blocking(move || {
        metadata::save_manual_for_game(&game_id, meta)?;
        let refreshed = games::detect_all();
        *shared.lock().unwrap() = refreshed.clone();
        Ok(refreshed)
    })
    .await?;
    let _ = app.emit("games-updated", refreshed.clone());
    Ok(refreshed)
}

#[tauri::command]
async fn remove_custom_game(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<games::Game>, String> {
    let shared = state.games.clone();
    blocking(move || {
        store::remove_custom_game(&id)?;
        let refreshed = games::detect_all();
        *shared.lock().unwrap() = refreshed.clone();
        Ok(refreshed)
    })
    .await
}

#[tauri::command]
fn capture_status(state: State<'_, AppState>) -> capture::CaptureStatus {
    state.capture.lock().unwrap().status()
}

#[tauri::command]
async fn start_capture(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> Result<capture::CaptureStatus, String> {
    let (cap, games) = (state.capture.clone(), state.games.clone());
    let st = blocking(move || {
        let list = games.lock().unwrap().clone();
        capture::start_manual(&cap, &list, &game_id)?;
        Ok(cap.lock().unwrap().status())
    })
    .await?;
    state.overlay.apply_config(&app, st.active.then_some(st.pid));
    Ok(st)
}

#[tauri::command]
async fn stop_capture(app: AppHandle, state: State<'_, AppState>) -> Result<Option<store::Session>, String> {
    let cap = state.capture.clone();
    let res = blocking(move || capture::stop_manual(&cap).transpose()).await;
    let st = state.capture.lock().unwrap().status();
    state.overlay.apply_config(&app, st.active.then_some(st.pid));
    state.updater.on_capture_ended(&app, &state.capture, &state.overlay);
    res
}

#[tauri::command]
fn list_sessions() -> Vec<store::Session> {
    store::load_sessions()
}

#[tauri::command]
fn delete_session(id: String) -> Result<(), String> {
    store::delete_session(&id)
}

#[tauri::command]
fn label_session(id: String, label: String) -> Result<(), String> {
    store::set_session_label(&id, &label)
}

#[tauri::command]
fn get_config() -> store::Config {
    store::load_config()
}

#[tauri::command]
async fn set_config(app: AppHandle, state: State<'_, AppState>, config: store::Config) -> Result<(), String> {
    store::save_config(&config)?;
    let st = state.capture.lock().unwrap().status();
    let ov = state.overlay.clone();
    let app_c = app.clone();
    let pid = st.active.then_some(st.pid);
    // Executa fora da UI thread para evitar deadlock do WebView2 no Windows ao criar/mover janela overlay
    let _ = tauri::async_runtime::spawn_blocking(move || {
        ov.apply_config(&app_c, pid);
    })
    .await;
    let _ = app.emit("config-updated", &config);
    Ok(())
}

#[tauri::command]
fn overlay_runtime(state: State<'_, AppState>) -> overlay::OverlayRuntime {
    state.overlay.runtime()
}

#[tauri::command]
fn overlay_telemetry(state: State<'_, AppState>) -> Option<overlay::LiveTelemetry> {
    state.overlay.current_telemetry(&state.capture)
}

#[tauri::command]
fn get_companion_status() -> shared_mem::CompanionStatus {
    shared_mem::companion_status()
}

#[tauri::command]
async fn set_overlay_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<overlay::OverlayRuntime, String> {
    logger::info("OVERLAY", format!("set_overlay_preview(enabled={enabled})"));
    let ov = state.overlay.clone();
    tauri::async_runtime::spawn_blocking(move || ov.set_preview(&app, enabled))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn trigger_overlay_stutter(app: AppHandle) {
    let _ = app.emit_to("overlay", "overlay-test-stutter", ());
}

#[tauri::command]
async fn generate_report(state: State<'_, AppState>, open: bool) -> Result<String, String> {
    let games = state.games.clone();
    blocking(move || {
        let list = games.lock().unwrap().clone();
        let path = report::generate(&list)?;
        if open {
            tauri_plugin_opener::open_path(&path, None::<&str>).map_err(|e| e.to_string())?;
        }
        Ok(path.to_string_lossy().into())
    })
    .await
}

#[tauri::command]
fn open_data_folder() -> Result<(), String> {
    tauri_plugin_opener::open_path(store::root(), None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_logs_folder() -> Result<(), String> {
    tauri_plugin_opener::open_path(logger::logs_dir(), None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_recent_logs(max_lines: Option<usize>) -> String {
    logger::read_recent(max_lines.unwrap_or(150))
}

#[tauri::command]
fn log_frontend_error(source: String, message: String) {
    logger::error("FRONTEND", format!("{source}: {message}"));
}

#[derive(serde::Serialize)]
struct LaunchOutcome {
    game_name: String,
    started_capture: bool,
    measure: bool,
}

#[tauri::command]
async fn launch_game(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    measure: bool,
) -> Result<LaunchOutcome, String> {
    let (shared, cap) = (state.games.clone(), state.capture.clone());
    let outcome = blocking(move || {
        let mut list = shared.lock().unwrap().clone();
        if list.is_empty() {
            list = games::detect_all();
        }
        let game = list
            .into_iter()
            .find(|g| g.id == game_id)
            .ok_or("Jogo não encontrado")?;

        // Se o usuário pediu "Jogar e medir" e o jogo já estiver aberto, anexa direto sem duplicar o processo
        if measure && capture::start_if_running(&cap, &game)? {
            return Ok(LaunchOutcome {
                game_name: game.name,
                started_capture: true,
                measure: true,
            });
        }

        let target = games::resolve_launch_target(&game)?;
        match target {
            games::LaunchTarget::Url(url) => {
                tauri_plugin_opener::open_url(&url, None::<&str>)
                    .map_err(|e| format!("Não foi possível abrir {}: {e}", game.name))?;
            }
            games::LaunchTarget::Exe(exe) => {
                let mut cmd = Command::new(&exe);
                if let Some(dir) = exe.parent() {
                    cmd.current_dir(dir);
                }
                if let Err(err) = cmd.spawn() {
                    if err.raw_os_error() == Some(740) {
                        tauri_plugin_opener::open_path(&exe, None::<&str>)
                            .map_err(|e| format!("Não foi possível abrir {}: {e}", game.name))?;
                    } else {
                        return Err(format!("Não foi possível abrir {}: {err}", game.name));
                    }
                }
            }
            games::LaunchTarget::ExeWithArgs(exe, args) => {
                let mut cmd = Command::new(&exe);
                cmd.args(&args);
                if let Some(dir) = exe.parent() {
                    cmd.current_dir(dir);
                }
                if let Err(err) = cmd.spawn() {
                    if err.raw_os_error() == Some(740) {
                        win_elevate::run_elevated(&exe, &args, false)
                            .map_err(|e| format!("Não foi possível abrir {}: {e}", game.name))?;
                    } else {
                        return Err(format!("Não foi possível abrir {}: {err}", game.name));
                    }
                }
            }
        }
        capture::note_launched(&cap, &game.id, measure);
        Ok(LaunchOutcome {
            game_name: game.name,
            started_capture: false,
            measure,
        })
    })
    .await?;

    if outcome.started_capture {
        let st = state.capture.lock().unwrap().status();
        state.overlay.apply_config(&app, st.active.then_some(st.pid));
        let _ = app.emit("capture-status", &st);
    }
    // Estilo EA App: minimiza para a área de notificação ao abrir o jogo e reabre ao encerrar
    hide_main_to_tray(&app);
    Ok(outcome)
}

#[tauri::command]
async fn install_game(state: State<'_, AppState>, game_id: String) -> Result<String, String> {
    let shared = state.games.clone();
    blocking(move || {
        let mut list = shared.lock().unwrap().clone();
        if list.is_empty() {
            list = games::detect_all();
        }
        let game = list
            .into_iter()
            .find(|g| g.id == game_id)
            .ok_or("Jogo não encontrado")?;
        let target = games::resolve_install_target(&game)?;
        match target {
            games::LaunchTarget::Url(url) => {
                tauri_plugin_opener::open_url(&url, None::<&str>)
                    .map_err(|e| format!("Não foi possível abrir o instalador de {}: {e}", game.name))?;
            }
            games::LaunchTarget::Exe(exe) => {
                let mut cmd = Command::new(&exe);
                if let Some(dir) = exe.parent() {
                    cmd.current_dir(dir);
                }
                cmd.spawn()
                    .map_err(|e| format!("Não foi possível abrir o launcher de {}: {e}", game.name))?;
            }
            games::LaunchTarget::ExeWithArgs(exe, args) => {
                let mut cmd = Command::new(&exe);
                cmd.args(&args);
                cmd.spawn()
                    .map_err(|e| format!("Não foi possível abrir o launcher de {}: {e}", game.name))?;
            }
        }
        Ok(game.name)
    })
    .await
}

#[tauri::command]
async fn sync_libraries(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<games::Game>, String> {
    let shared = state.games.clone();
    let list = blocking(move || {
        let cfg = store::load_config().library_integrations;
        let _ = library_sync::refresh_steam_online_cache(&cfg);
        let refreshed = games::detect_all();
        *shared.lock().unwrap() = refreshed.clone();
        Ok(refreshed)
    })
    .await?;
    let _ = app.emit("games-updated", &list);
    spawn_enrich_metadata(app, state.games.clone());
    Ok(list)
}

#[tauri::command]
fn detect_steam_account() -> Option<String> {
    library_sync::detect_steam_id64()
}

#[tauri::command]
fn detect_library_sources() -> library_sync::DetectedLibrarySources {
    library_sync::detect_library_sources()
}

#[tauri::command]
fn list_store_connectors() -> Vec<store_connectors::StoreConnectorStatus> {
    store_connectors::list_statuses()
}

#[tauri::command]
async fn connect_store_account(
    app: AppHandle,
    state: State<'_, AppState>,
    store: String,
    force_login: Option<bool>,
) -> Result<(), String> {
    let shared = state.games.clone();
    let force = force_login.unwrap_or(false);
    blocking(move || store_connectors::open_store_auth(app, shared, store, force)).await
}

#[tauri::command]
async fn disconnect_store_account(
    app: AppHandle,
    state: State<'_, AppState>,
    store: String,
) -> Result<Vec<games::Game>, String> {
    let shared = state.games.clone();
    let list = blocking(move || {
        store_connectors::disconnect_store(&store)?;
        let refreshed = games::detect_all();
        *shared.lock().unwrap() = refreshed.clone();
        Ok(refreshed)
    })
    .await?;
    let _ = app.emit("games-updated", &list);
    Ok(list)
}

#[tauri::command]
fn open_game_folder(state: State<'_, AppState>, game_id: String) -> Result<(), String> {
    let dir = state
        .games
        .lock()
        .unwrap()
        .iter()
        .find(|g| g.id == game_id)
        .map(|g| g.install_dir.clone())
        .ok_or("Jogo não encontrado")?;
    tauri_plugin_opener::open_path(dir, None::<&str>).map_err(|e| e.to_string())
}

fn format_autostart_value(exe: &std::path::Path) -> String {
    format!("\"{}\" --minimized", exe.display())
}

#[tauri::command]
fn get_autostart() -> bool {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    hkcu.open_subkey(AUTOSTART_RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(AUTOSTART_VALUE_NAME))
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

#[tauri::command]
async fn set_autostart(enabled: bool) -> Result<bool, String> {
    blocking(move || {
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey(AUTOSTART_RUN_KEY)
            .map_err(|e| format!("Falha ao acessar inicialização do Windows: {e}"))?;
        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let val = format_autostart_value(&exe);
            key.set_value(AUTOSTART_VALUE_NAME, &val)
                .map_err(|e| format!("Falha ao ativar inicialização com o Windows: {e}"))?;
        } else {
            let _ = key.delete_value(AUTOSTART_VALUE_NAME);
        }
        Ok(get_autostart())
    })
    .await
}

#[tauri::command]
fn get_update_status(state: State<'_, AppState>) -> updater::UpdateStatus {
    state.updater.status()
}

#[tauri::command]
async fn check_for_updates(
    app: AppHandle,
    state: State<'_, AppState>,
    force: bool,
) -> Result<updater::UpdateStatus, String> {
    Ok(state
        .updater
        .check_and_download(&app, &state.capture, force)
        .await)
}

#[tauri::command]
async fn install_pending_update(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state
        .updater
        .install_latest_and_restart(&app, &state.capture, &state.overlay)
        .await
}

#[tauri::command]
fn set_update_on_game_exit(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> updater::UpdateStatus {
    state
        .updater
        .set_install_on_game_exit(&app, &state.capture, &state.overlay, enabled)
}

#[tauri::command]
fn set_console_mode_active(
    app: AppHandle,
    state: State<'_, AppState>,
    active: bool,
) -> Result<(), String> {
    state.console_pad.set_active(&app, active)
}

#[tauri::command]
fn save_share_card(filename: String, png_bytes: Vec<u8>) -> Result<String, String> {
    let safe_name: String = filename
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '_' })
        .collect();
    let final_name = if safe_name.ends_with(".png") {
        safe_name
    } else {
        format!("{safe_name}.png")
    };
    let dir = store::dir("cards");
    let path = dir.join(final_name);
    std::fs::write(&path, png_bytes).map_err(|e| format!("Falha ao salvar card: {e}"))?;
    Ok(path.to_string_lossy().to_string())
}

fn format_tray_update_label(ver: &str) -> String {
    let cur = env!("CARGO_PKG_VERSION").trim().trim_start_matches(['v', 'V']);
    let cur_base = cur.split(['-', '+']).next().unwrap_or(cur);
    let clean = ver.trim().trim_start_matches(['v', 'V']);
    if let Some((base, pre)) = clean.split_once('-') {
        if base == cur_base {
            if let Ok(n) = pre.parse::<u32>() {
                return format!("v{base} · build {n}");
            }
        }
        return format!("v{base}");
    }
    format!("v{clean}")
}

fn build_tray_menu(app: &AppHandle, ready_version: Option<&str>) -> tauri::Result<Menu<tauri::Wry>> {
    let open = MenuItem::with_id(app, "open", "Abrir VONRYX", true, None::<&str>)?;
    let toggle_ov = MenuItem::with_id(app, "toggle_overlay", "Alternar Overlay (Alt+Shift+O)", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
    if let Some(ver) = ready_version {
        let label = format!("Atualizar VONRYX ({}) e reiniciar", format_tray_update_label(ver));
        let upd_item = MenuItem::with_id(app, "install_update", label, true, None::<&str>)?;
        let sep = PredefinedMenuItem::separator(app)?;
        Menu::with_items(app, &[&upd_item, &sep, &open, &toggle_ov, &quit])
    } else {
        Menu::with_items(app, &[&open, &toggle_ov, &quit])
    }
}

pub(crate) fn sync_tray_for_update(app: &AppHandle, ready_version: Option<&str>) {
    let Some(tray) = app.tray_by_id("main") else {
        return;
    };
    if let Ok(menu) = build_tray_menu(app, ready_version) {
        let _ = tray.set_menu(Some(menu));
    }
    let tip = match ready_version {
        Some(ver) => format!("VONRYX · Atualização {} pronta", format_tray_update_label(ver)),
        None => "VONRYX".to_string(),
    };
    let _ = tray.set_tooltip(Some(tip));
}

fn hide_main_to_tray(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_always_on_top(true);
        let _ = w.set_focus();
        let _ = w.set_always_on_top(false);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Modo auxiliar nativo elevado (`--capture-relay`) acionado via ShellExecuteExW("runas") sem abrir janela
    if capture::try_run_relay_from_args() {
        return;
    }
    logger::install_panic_hook();
    let reopened_after_update = updater::take_reopen_after_update();
    let start_minimized = std::env::args().any(|a| a == "--minimized") && !reopened_after_update;
    logger::info(
        "BOOT",
        format!(
            "iniciando VONRYX {} (semver={}, elevado={}, perf_log_users={}, etw_ok={}, minimized={}, post_update={})",
            format_internal_build(env!("CARGO_PKG_VERSION")),
            env!("CARGO_PKG_VERSION"),
            capture::elevated(),
            capture::in_perf_log_users(),
            capture::can_trace_etw(),
            start_minimized,
            reopened_after_update
        ),
    );
    // Evita processo preso no Gerenciador de Tarefas (colisão do WebView2) quando já existe instância rodando
    let Some(instance_guard) = single_instance::acquire("Local\\VONRYX_SHOW_WINDOW", !start_minimized) else {
        logger::info("BOOT", "instancia secundaria detectada; sinalizando janela existente e encerrando");
        return;
    };

    let state = AppState {
        games: Arc::new(Mutex::new(Vec::new())),
        capture: Arc::new(Mutex::new(capture::Capture::default())),
        overlay: overlay::OverlayManager::new(),
        updater: updater::UpdaterManager::new(),
        console_pad: console_pad::ConsolePadManager::new(),
    };
    state.console_pad.restore_if_orphaned();
    let (
        games_bg,
        games_ov,
        cap_bg,
        cap_quit,
        cap_run_exit,
        cap_ov,
        cap_tray,
        cap_upd,
        ov_setup,
        ov_tray,
        ov_post_game,
        upd_setup,
        upd_tray,
        pad_quit,
        pad_run_exit,
    ) = (
        state.games.clone(),
        state.games.clone(),
        state.capture.clone(),
        state.capture.clone(),
        state.capture.clone(),
        state.capture.clone(),
        state.capture.clone(),
        state.capture.clone(),
        state.overlay.clone(),
        state.overlay.clone(),
        state.overlay.clone(),
        state.updater.clone(),
        state.updater.clone(),
        state.console_pad.clone(),
        state.console_pad.clone(),
    );

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(state)
        .setup(move |app| {
            let show_handle = app.handle().clone();
            instance_guard.listen(move || show_main(&show_handle));

            if let Some(w) = app.get_webview_window("main") {
                // Ajusta largura ideal para monitores ultrawide (21:9+ -> 1460x780) mantendo 1240x780 em 16:9
                if let Ok(Some(mon)) = w.current_monitor() {
                    let scale = mon.scale_factor().max(1.0);
                    let mw = mon.size().width as f64 / scale;
                    let mh = mon.size().height as f64 / scale;
                    let target_w: f64 = if mw / mh.max(1.0) >= 2.0 { 1460.0 } else { 1240.0 };
                    let target_h: f64 = 780.0;
                    let final_w = target_w.min((mw - 80.0).max(960.0));
                    let final_h = target_h.min((mh - 80.0).max(620.0));
                    let _ = w.set_size(tauri::LogicalSize::new(final_w, final_h));
                    let _ = w.center();
                }
                if !start_minimized {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }
            // Ícone na bandeja: a janela pode fechar e o VONRYX continua monitorando
            let menu = build_tray_menu(app.handle(), None)?;
            let cap_exit = cap_quit.clone();
            let cap_tray_upd = cap_tray.clone();
            let ov_tray_upd = ov_tray.clone();
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("VONRYX")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, e| match e.id.as_ref() {
                    "install_update" => {
                        let app_c = app.clone();
                        let cap_c = cap_tray_upd.clone();
                        let ov_c = ov_tray_upd.clone();
                        let upd_c = upd_tray.clone();
                        tauri::async_runtime::spawn(async move {
                            if let Err(err) = upd_c.install_latest_and_restart(&app_c, &cap_c, &ov_c).await {
                                logger::warn("UPDATER", format!("falha ao atualizar pela bandeja: {err}"));
                                show_main(&app_c);
                            }
                        });
                    }
                    "open" => show_main(app),
                    "toggle_overlay" => {
                        let app_c = app.clone();
                        let cap_c = cap_tray.clone();
                        let ov_c = ov_tray.clone();
                        // Executa fora da UI thread para evitar deadlock do WebView2 ao criar/mostrar o overlay
                        std::thread::spawn(move || {
                            let st = cap_c.lock().unwrap().status();
                            ov_c.toggle_visibility(&app_c, st.active.then_some(st.pid));
                        });
                    }
                    "quit" => {
                        pad_quit.shutdown();
                        shared_mem::clear_rtss_osd();
                        capture::shutdown(&cap_exit);
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;

            overlay::init(app.handle(), ov_setup, cap_ov, games_ov);
            let upd_post_game = upd_setup.clone();
            let cap_post_game = cap_upd.clone();
            upd_setup.spawn_background_watcher(app.handle().clone(), cap_upd);

            // Detecta os jogos uma vez, busca metadados faltantes em segundo plano e inicia o monitor
            {
                let g = games_bg.clone();
                let app_h = app.handle().clone();
                std::thread::spawn(move || {
                    let found = games::detect_all();
                    logger::info("GAMES", format!("biblioteca inicial detectada: {} jogo(s)", found.len()));
                    {
                        let mut cur = g.lock().unwrap();
                        if cur.is_empty() {
                            *cur = found;
                        }
                    }
                    let _ = app_h.emit("games-updated", g.lock().unwrap().clone());
                    spawn_enrich_metadata(app_h, g);
                });
            }
            let (h1, h2, h3) = (app.handle().clone(), app.handle().clone(), app.handle().clone());
            capture::spawn_monitor(
                cap_bg.clone(),
                games_bg.clone(),
                move |st| {
                    let ended = !st.active;
                    logger::info(
                        "CAPTURE",
                        format!(
                            "status active={} game={} pid={} fallback={}",
                            st.active, st.game_name, st.pid, st.fallback_active
                        ),
                    );
                    let _ = h1.emit("capture-status", st);
                    if ended {
                        upd_post_game.on_capture_ended(&h1, &cap_post_game, &ov_post_game);
                    }
                },
                move |res| {
                    let _ = match res {
                        Ok(s) => {
                            logger::info(
                                "CAPTURE",
                                format!("sessao salva: {} avg={:.1}fps dur={:.0}s", s.game_name, s.metrics.avg_fps, s.metrics.duration_s),
                            );
                            h2.emit("session-saved", s)
                        }
                        Err(e) => {
                            logger::error("CAPTURE", format!("erro ao encerrar sessao: {e}"));
                            h2.emit("session-error", e)
                        }
                    };
                },
                move || {
                    show_main(&h3);
                },
            );
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    // Fechar = esconder na bandeja (libera a interface, mantém o núcleo leve)
                    api.prevent_close();
                    let _ = window.hide();
                    let st = window.state::<AppState>();
                    let cap_st = st.capture.lock().unwrap().status();
                    st.overlay.clear_preview(window.app_handle(), cap_st.active.then_some(cap_st.pid));
                } else if window.label() == "store-auth" {
                    // Permite fechar normalmente a janela de login da loja e avisa o frontend
                    let _ = window.app_handle().emit("store-auth-closed", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            run_diagnosis,
            get_diagnosis,
            list_applied_tweaks,
            apply_tweak,
            apply_all_safe_tweaks,
            revert_tweak,
            revert_all_tweaks,
            list_optimized_games,
            list_optimized_profiles,
            get_game_optimization,
            apply_game_optimization,
            revert_game_optimization,
            list_games,
            pick_game_exe,
            pick_folder,
            add_custom_game,
            remove_custom_game,
            refresh_metadata,
            search_game_metadata,
            apply_game_metadata,
            capture_status,
            start_capture,
            stop_capture,
            list_sessions,
            delete_session,
            label_session,
            get_config,
            set_config,
            overlay_runtime,
            overlay_telemetry,
            get_companion_status,
            set_overlay_preview,
            trigger_overlay_stutter,
            generate_report,
            open_data_folder,
            open_logs_folder,
            get_recent_logs,
            log_frontend_error,
            launch_game,
            install_game,
            sync_libraries,
            detect_steam_account,
            detect_library_sources,
            list_store_connectors,
            connect_store_account,
            disconnect_store_account,
            open_game_folder,
            get_autostart,
            set_autostart,
            get_update_status,
            check_for_updates,
            install_pending_update,
            set_update_on_game_exit,
            set_console_mode_active,
            save_share_card
        ])
        .build(tauri::generate_context!())
        .expect("erro ao iniciar o VONRYX")
        .run(move |_app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                pad_run_exit.shutdown();
                shared_mem::clear_rtss_osd();
                capture::shutdown(&cap_run_exit);
            }
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn openfilenamew_size_matches_win64() {
        assert_eq!(std::mem::size_of::<super::OpenFileNameW>(), 152);
    }

    #[test]
    fn browseinfow_size_matches_win64() {
        assert_eq!(std::mem::size_of::<super::BrowseInfoW>(), 64);
    }

    #[test]
    fn internal_build_label_and_semver_progression() {
        assert_eq!(super::format_internal_build("0.3.2-1"), "v0.3.2(001)");
        assert_eq!(super::format_internal_build("0.3.2-12"), "v0.3.2(012)");
        assert_eq!(super::format_internal_build("0.3.1"), "v0.3.1");

        // Garante que o tauri-plugin-updater detecta 0.3.1 -> 0.3.2-1 -> 0.3.2-2 -> 0.3.2-10
        let v31 = semver::Version::parse("0.3.1").unwrap();
        let b1 = semver::Version::parse("0.3.2-1").unwrap();
        let b2 = semver::Version::parse("0.3.2-2").unwrap();
        let b10 = semver::Version::parse("0.3.2-10").unwrap();
        assert!(b1 > v31);
        assert!(b2 > b1);
        assert!(b10 > b2);
    }

    #[test]
    fn tray_update_label_highlights_build_only_when_base_matches() {
        let cur = env!("CARGO_PKG_VERSION").split(['-', '+']).next().unwrap();
        assert_eq!(
            super::format_tray_update_label(&format!("{cur}-99")),
            format!("v{cur} · build 99")
        );
        assert_eq!(super::format_tray_update_label("0.4.0-1"), "v0.4.0");
        assert_eq!(super::format_tray_update_label("0.4.0"), "v0.4.0");
    }

    #[test]
    fn autostart_registry_value_quotes_path_with_minimized_flag() {
        let p = std::path::Path::new(r"C:\Program Files\VONRYX\vonryx.exe");
        assert_eq!(
            super::format_autostart_value(p),
            r#""C:\Program Files\VONRYX\vonryx.exe" --minimized"#
        );
    }
}
