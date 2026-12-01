mod capture;
mod diagnostics;
mod game_optimizer;
mod games;
mod metadata;
mod metrics;
mod overlay;
mod report;
mod single_instance;
mod store;
mod telemetry;
mod tweaks;

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const AUTOSTART_TASK: &str = "VONRYX";

struct AppState {
    games: Arc<Mutex<Vec<games::Game>>>,
    capture: capture::Shared,
    overlay: overlay::OverlayManager,
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn run_diagnosis() -> Result<diagnostics::Diagnosis, String> {
    blocking(|| {
        let d = diagnostics::run()?;
        store::save_diagnosis(&d)?;
        Ok(d)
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

#[tauri::command]
async fn pick_game_exe(window: tauri::WebviewWindow) -> Result<Option<String>, String> {
    let hwnd = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    blocking(move || {
        #[link(name = "comdlg32")]
        unsafe extern "system" {
            fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
        }
        const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
        const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
        const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
        const OFN_EXPLORER: u32 = 0x0008_0000;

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
            return Ok(None);
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Ok(Some(String::from_utf16_lossy(&buf[..end])))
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
fn set_config(app: AppHandle, state: State<'_, AppState>, config: store::Config) -> Result<(), String> {
    store::save_config(&config)?;
    let st = state.capture.lock().unwrap().status();
    state.overlay.apply_config(&app, st.active.then_some(st.pid));
    Ok(())
}

#[tauri::command]
fn overlay_runtime(state: State<'_, AppState>) -> overlay::OverlayRuntime {
    state.overlay.runtime()
}

#[tauri::command]
fn set_overlay_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> overlay::OverlayRuntime {
    state.overlay.set_preview(&app, enabled)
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

#[tauri::command]
fn get_autostart() -> bool {
    Command::new("schtasks")
        .args(["/Query", "/TN", AUTOSTART_TASK])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[tauri::command]
async fn set_autostart(enabled: bool) -> Result<bool, String> {
    blocking(move || {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let tr = format!("\"{}\" --minimized", exe.display());
        let args: Vec<String> = if enabled {
            vec![
                "/Create".into(), "/TN".into(), AUTOSTART_TASK.into(),
                "/TR".into(), tr,
                "/SC".into(), "ONLOGON".into(),
                "/RL".into(), "HIGHEST".into(),
                "/F".into(),
            ]
        } else {
            vec!["/Delete".into(), "/TN".into(), AUTOSTART_TASK.into(), "/F".into()]
        };
        if capture::elevated() {
            let st = Command::new("schtasks")
                .args(&args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| format!("Falha ao configurar inicialização: {e}"))?;
            if !st.success() && enabled {
                return Err("Não foi possível criar a tarefa de inicialização no Windows".into());
            }
        } else {
            let quoted: Vec<String> = args
                .iter()
                .map(|a| format!("'\"{}\"'", a.replace('"', "\\\"").replace('\'', "''")))
                .collect();
            let ps = format!(
                "Start-Process -FilePath 'schtasks.exe' -ArgumentList {} -Verb RunAs -Wait -WindowStyle Hidden",
                quoted.join(",")
            );
            Command::new("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| format!("Falha ao pedir permissão: {e}"))?;
        }
        let now = get_autostart();
        if now != enabled {
            return Err("Permissão cancelada ou não foi possível alterar a inicialização".into());
        }
        Ok(now)
    })
    .await
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let start_minimized = std::env::args().any(|a| a == "--minimized");
    // Evita processo preso no Gerenciador de Tarefas (colisão do WebView2) quando já existe instância rodando
    let Some(instance_guard) = single_instance::acquire("Local\\VONRYX_SHOW_WINDOW", !start_minimized) else {
        return;
    };

    let state = AppState {
        games: Arc::new(Mutex::new(Vec::new())),
        capture: Arc::new(Mutex::new(capture::Capture::default())),
        overlay: overlay::OverlayManager::new(),
    };
    let (games_bg, cap_bg, cap_quit, cap_ov, cap_tray, ov_setup, ov_tray) = (
        state.games.clone(),
        state.capture.clone(),
        state.capture.clone(),
        state.capture.clone(),
        state.capture.clone(),
        state.overlay.clone(),
        state.overlay.clone(),
    );

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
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
            let open = MenuItem::with_id(app, "open", "Abrir VONRYX", true, None::<&str>)?;
            let toggle_ov = MenuItem::with_id(app, "toggle_overlay", "Alternar Overlay (Alt+Shift+O)", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &toggle_ov, &quit])?;
            let cap_exit = cap_quit.clone();
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("VONRYX")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, e| match e.id.as_ref() {
                    "open" => show_main(app),
                    "toggle_overlay" => {
                        let st = cap_tray.lock().unwrap().status();
                        ov_tray.toggle_visibility(app, st.active.then_some(st.pid));
                    }
                    "quit" => {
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

            overlay::init(app.handle(), ov_setup, cap_ov);

            // Detecta os jogos uma vez, busca metadados faltantes em segundo plano e inicia o monitor
            {
                let g = games_bg.clone();
                let app_h = app.handle().clone();
                std::thread::spawn(move || {
                    let found = games::detect_all();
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
            let (h1, h2) = (app.handle().clone(), app.handle().clone());
            capture::spawn_monitor(
                cap_bg.clone(),
                games_bg.clone(),
                move |st| {
                    let _ = h1.emit("capture-status", st);
                },
                move |res| {
                    let _ = match res {
                        Ok(s) => h2.emit("session-saved", s),
                        Err(e) => h2.emit("session-error", e),
                    };
                },
            );
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Fechar = esconder na bandeja (libera a interface, mantém o núcleo leve)
                api.prevent_close();
                let _ = window.hide();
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
            get_game_optimization,
            apply_game_optimization,
            revert_game_optimization,
            list_games,
            pick_game_exe,
            add_custom_game,
            remove_custom_game,
            capture_status,
            start_capture,
            stop_capture,
            list_sessions,
            delete_session,
            label_session,
            get_config,
            set_config,
            overlay_runtime,
            set_overlay_preview,
            trigger_overlay_stutter,
            generate_report,
            open_data_folder,
            open_game_folder,
            get_autostart,
            set_autostart
        ])
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o VONRYX");
}

#[cfg(test)]
mod tests {
    #[test]
    fn openfilenamew_size_matches_win64() {
        assert_eq!(std::mem::size_of::<super::OpenFileNameW>(), 152);
    }
}
