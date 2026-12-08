//! Suporte nativo ao botão Xbox Guide (`XB`) no Modo Console:
//! 1. Ao entrar no Modo Console, pausa automaticamente a interceptação da Xbox Game Bar
//!    (`HKCU\Software\Microsoft\GameBar\UseNexusForGameBarEnabled = 0`), gravando antes
//!    um backup em disco (`console_nexus_backup.json`) para restaurar exatamente ao estado
//!    anterior ao sair do Modo Console, ao fechar o app ou na próxima inicialização caso
//!    ocorra encerramento inesperado.
//! 2. Faz polling leve (`XInputGetStateEx`, ordinal 100 em `xinput1_4.dll` / `xinput1_3.dll`)
//!    apenas enquanto o Modo Console está ativo e o VONRYX está em primeiro plano, emitindo
//!    `"console-guide-pressed"` quando o botão Guia (`0x0400`) é pressionado.

use crate::{logger, store};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::os::raw::c_char;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use winreg::enums::*;
use winreg::RegKey;

const GAMEBAR_REG_PATH: &str = "Software\\Microsoft\\GameBar";
const USE_NEXUS_VALUE: &str = "UseNexusForGameBarEnabled";
const BACKUP_FILE: &str = "console_nexus_backup.json";

const XINPUT_MAX_SLOTS: usize = 4;
const XINPUT_GAMEPAD_GUIDE: u16 = 0x0400;
const XINPUT_POLL_MS: u64 = 20;
const ERROR_SUCCESS: u32 = 0;

const HWND_BROADCAST: isize = 0xffff;
const WM_SETTINGCHANGE: u32 = 0x001A;
const SMTO_ABORTIFHUNG: u32 = 0x0002;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct XInputGamepad {
    pub w_buttons: u16,
    pub b_left_trigger: u8,
    pub b_right_trigger: u8,
    pub s_thumb_lx: i16,
    pub s_thumb_ly: i16,
    pub s_thumb_rx: i16,
    pub s_thumb_ry: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct XInputState {
    pub dw_packet_number: u32,
    pub gamepad: XInputGamepad,
}

type XInputGetStateExFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;
    fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const c_char) -> *mut c_void;
    fn FreeLibrary(h_lib_module: *mut c_void) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, lpdw_process_id: *mut u32) -> u32;
    fn SendMessageTimeoutW(
        hwnd: isize,
        msg: u32,
        w_param: usize,
        l_param: *const u16,
        fu_flags: u32,
        u_timeout: u32,
        lpdw_result: *mut usize,
    ) -> isize;
}

#[derive(Debug, Serialize, Deserialize)]
struct NexusBackup {
    previous: Option<u32>,
}

#[derive(Clone)]
pub struct ConsolePadManager {
    inner: Arc<Inner>,
}

struct Inner {
    active: AtomicBool,
    generation: AtomicU64,
    reg_lock: Mutex<()>,
}

impl Default for ConsolePadManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ConsolePadManager {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                active: AtomicBool::new(false),
                generation: AtomicU64::new(0),
                reg_lock: Mutex::new(()),
            }),
        }
    }

    /// Restaura a configuração da Xbox Game Bar caso uma sessão anterior em Modo Console tenha encerrado sem limpar.
    pub fn restore_if_orphaned(&self) {
        let _g = self.inner.reg_lock.lock().unwrap();
        restore_nexus_from_backup();
    }

    /// Ativa/desativa a pausa automática da Xbox Game Bar no botão `XB` e o polling nativo de `XInputGetStateEx`.
    pub fn set_active(&self, app: &AppHandle, enabled: bool) -> Result<(), String> {
        if enabled {
            {
                let _g = self.inner.reg_lock.lock().unwrap();
                pause_nexus_with_backup()?;
            }
            let epoch = self.inner.generation.fetch_add(1, Ordering::SeqCst) + 1;
            self.inner.active.store(true, Ordering::SeqCst);
            self.spawn_xinput_watcher(app.clone(), epoch);
        } else {
            self.inner.active.store(false, Ordering::SeqCst);
            self.inner.generation.fetch_add(1, Ordering::SeqCst);
            {
                let _g = self.inner.reg_lock.lock().unwrap();
                restore_nexus_from_backup();
            }
        }
        Ok(())
    }

    /// Encerramento limpo ao fechar o aplicativo.
    pub fn shutdown(&self) {
        self.inner.active.store(false, Ordering::SeqCst);
        self.inner.generation.fetch_add(1, Ordering::SeqCst);
        let _g = self.inner.reg_lock.lock().unwrap();
        restore_nexus_from_backup();
    }

    fn spawn_xinput_watcher(&self, app: AppHandle, epoch: u64) {
        let inner = self.inner.clone();
        std::thread::Builder::new()
            .name("vonryx-xinput-guide".into())
            .spawn(move || {
                let Some(loader) = XInputExLoader::load() else {
                    logger::warn("CONSOLE", "XInputGetStateEx indisponivel; mantendo leitura via Gamepad API");
                    return;
                };

                let self_pid = std::process::id();
                let mut prev_guide = [false; XINPUT_MAX_SLOTS];

                while inner.active.load(Ordering::SeqCst)
                    && inner.generation.load(Ordering::SeqCst) == epoch
                {
                    let fg_is_us = is_foreground_pid(self_pid);
                    let mut triggered = false;

                    for slot in 0..XINPUT_MAX_SLOTS {
                        let down = loader
                            .read_buttons(slot as u32)
                            .map(is_guide_button_pressed)
                            .unwrap_or(false);
                        if down && !prev_guide[slot] && fg_is_us {
                            triggered = true;
                        }
                        prev_guide[slot] = down;
                    }

                    if triggered {
                        let _ = app.emit("console-guide-pressed", ());
                    }

                    std::thread::sleep(Duration::from_millis(XINPUT_POLL_MS));
                }
            })
            .ok();
    }
}

struct XInputExLoader {
    hmod: *mut c_void,
    get_state_ex: XInputGetStateExFn,
}

unsafe impl Send for XInputExLoader {}
unsafe impl Sync for XInputExLoader {}

impl XInputExLoader {
    fn load() -> Option<Self> {
        for dll in ["xinput1_4.dll", "xinput1_3.dll"] {
            let wide: Vec<u16> = dll.encode_utf16().chain(std::iter::once(0)).collect();
            let hmod = unsafe { LoadLibraryW(wide.as_ptr()) };
            if hmod.is_null() {
                continue;
            }
            // Ordinal 100 = XInputGetStateEx (expõe XINPUT_GAMEPAD_GUIDE 0x0400)
            let proc = unsafe { GetProcAddress(hmod, 100usize as *const c_char) };
            if proc.is_null() {
                unsafe { FreeLibrary(hmod) };
                continue;
            }
            let get_state_ex: XInputGetStateExFn = unsafe { std::mem::transmute(proc) };
            return Some(Self { hmod, get_state_ex });
        }
        None
    }

    fn read_buttons(&self, slot: u32) -> Option<u16> {
        let mut st = XInputState::default();
        let rc = unsafe { (self.get_state_ex)(slot, &mut st) };
        if rc == ERROR_SUCCESS {
            Some(st.gamepad.w_buttons)
        } else {
            None
        }
    }
}

impl Drop for XInputExLoader {
    fn drop(&mut self) {
        if !self.hmod.is_null() {
            unsafe { FreeLibrary(self.hmod) };
        }
    }
}

fn is_guide_button_pressed(buttons: u16) -> bool {
    (buttons & XINPUT_GAMEPAD_GUIDE) != 0
}

fn is_foreground_pid(target_pid: u32) -> bool {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd == 0 {
        return false;
    }
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid == target_pid
}

fn backup_path() -> PathBuf {
    store::root().join(BACKUP_FILE)
}

fn read_nexus_dword() -> Option<u32> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(GAMEBAR_REG_PATH)
        .ok()?
        .get_value::<u32, _>(USE_NEXUS_VALUE)
        .ok()
}

fn write_nexus_dword(value: Option<u32>) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    match value {
        Some(v) => {
            let (key, _) = hkcu
                .create_subkey(GAMEBAR_REG_PATH)
                .map_err(|e| format!("Falha ao abrir HKCU\\{GAMEBAR_REG_PATH}: {e}"))?;
            key.set_value(USE_NEXUS_VALUE, &v)
                .map_err(|e| format!("Falha ao gravar {USE_NEXUS_VALUE}: {e}"))?;
        }
        None => {
            if let Ok(key) = hkcu.open_subkey_with_flags(GAMEBAR_REG_PATH, KEY_SET_VALUE) {
                let _ = key.delete_value(USE_NEXUS_VALUE);
            }
        }
    }
    notify_gamebar_setting_changed();
    Ok(())
}

fn notify_gamebar_setting_changed() {
    let wide: Vec<u16> = GAMEBAR_REG_PATH.encode_utf16().chain(std::iter::once(0)).collect();
    let mut res: usize = 0;
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            wide.as_ptr(),
            SMTO_ABORTIFHUNG,
            50,
            &mut res,
        );
    }
}

fn pause_nexus_with_backup() -> Result<(), String> {
    let path = backup_path();
    if !path.exists() {
        let prev = read_nexus_dword();
        let json = serde_json::to_string(&NexusBackup { previous: prev })
            .map_err(|e| format!("Falha ao serializar backup do GameBar: {e}"))?;
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&path, json).map_err(|e| format!("Falha ao salvar backup do GameBar: {e}"))?;
        if prev != Some(0) {
            write_nexus_dword(Some(0))?;
            logger::info("CONSOLE", "Xbox Game Bar pausada no botao XB durante o Modo Console");
        }
    } else if read_nexus_dword() != Some(0) {
        write_nexus_dword(Some(0))?;
    }
    Ok(())
}

fn restore_nexus_from_backup() {
    let path = backup_path();
    if !path.exists() {
        return;
    }
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(bak) = serde_json::from_str::<NexusBackup>(&raw) {
            if let Err(err) = write_nexus_dword(bak.previous) {
                logger::warn("CONSOLE", format!("falha ao restaurar GameBar XB: {err}"));
            } else {
                logger::info("CONSOLE", "configuracao original do botao XB da Xbox Game Bar restaurada");
            }
        }
    }
    let _ = std::fs::remove_file(&path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xinput_structs_match_win32_abi_sizes() {
        assert_eq!(std::mem::size_of::<XInputGamepad>(), 12);
        assert_eq!(std::mem::size_of::<XInputState>(), 16);
    }

    #[test]
    fn guide_bit_mask_detects_xb_button_without_false_positives() {
        assert!(is_guide_button_pressed(XINPUT_GAMEPAD_GUIDE));
        assert!(is_guide_button_pressed(XINPUT_GAMEPAD_GUIDE | 0x1000));
        assert!(!is_guide_button_pressed(0x0000));
        assert!(!is_guide_button_pressed(0xF000));
    }
}
