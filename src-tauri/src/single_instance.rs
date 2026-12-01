//! Instância única no Windows via evento nomeado (`Local\VONRYX_SHOW_WINDOW`).
//! Usa SDDL com rótulo de integridade Médio para permitir que um atalho normal (não elevado)
//! traga à frente a janela de uma instância já rodando como administrador na bandeja,
//! evitando travamento de perfil do WebView2 e processos duplicados no Gerenciador de Tarefas.

use std::ffi::c_void;

const EVENT_MODIFY_STATE: u32 = 0x0002;
const SDDL_REVISION_1: u32 = 1;
const ERROR_ALREADY_EXISTS: u32 = 183;
const INFINITE: u32 = 0xFFFF_FFFF;

#[repr(C)]
struct SecurityAttributes {
    n_length: u32,
    lp_security_descriptor: *mut c_void,
    b_inherit_handle: i32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenEventW(dw_desired_access: u32, b_inherit_handle: i32, lp_name: *const u16) -> *mut c_void;
    fn CreateEventW(
        lp_event_attributes: *const SecurityAttributes,
        b_manual_reset: i32,
        b_initial_state: i32,
        lp_name: *const u16,
    ) -> *mut c_void;
    fn SetEvent(h_event: *mut c_void) -> i32;
    fn WaitForSingleObject(h_handle: *mut c_void, dw_milliseconds: u32) -> u32;
    fn CloseHandle(h_object: *mut c_void) -> i32;
    fn GetLastError() -> u32;
    fn LocalFree(h_mem: *mut c_void) -> *mut c_void;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn AllowSetForegroundWindow(dw_process_id: u32) -> i32;
}

const ASFW_ANY: u32 = 0xFFFF_FFFF;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        string_sd: *const u16,
        revision: u32,
        sd_out: *mut *mut c_void,
        sd_size: *mut u32,
    ) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct InstanceGuard {
    handle: usize,
}

/// Tenta adquirir a instância única.
/// - Retorna `Some(InstanceGuard)` se esta for a primeira instância.
/// - Retorna `None` se já existir outra instância (que já foi sinalizada para abrir a janela).
pub fn acquire(name: &str, signal_existing: bool) -> Option<InstanceGuard> {
    let name_w = wide(name);
    unsafe {
        // 1. Se o evento já existe, libera foco para a instância atual, sinaliza e sai antes do WebView2 iniciar
        let existing = OpenEventW(EVENT_MODIFY_STATE, 0, name_w.as_ptr());
        if !existing.is_null() {
            if signal_existing {
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(existing);
            }
            CloseHandle(existing);
            return None;
        }

        // 2. Cria o evento com DACL para usuários autenticados + rótulo de integridade Médio
        let sddl = wide("D:(A;;GA;;;AU)S:(ML;;NW;;;ME)");
        let mut sd: *mut c_void = std::ptr::null_mut();
        let has_sd = ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        ) != 0;

        let sa = SecurityAttributes {
            n_length: std::mem::size_of::<SecurityAttributes>() as u32,
            lp_security_descriptor: sd,
            b_inherit_handle: 0,
        };
        let handle = CreateEventW(
            if has_sd { &sa } else { std::ptr::null() },
            0, // auto-reset
            0, // inicial não sinalizado
            name_w.as_ptr(),
        );
        let err = GetLastError();
        if !sd.is_null() {
            LocalFree(sd);
        }
        if handle.is_null() {
            // Falha inesperada (ex.: permissão); não bloqueia a inicialização
            return Some(InstanceGuard { handle: 0 });
        }
        if err == ERROR_ALREADY_EXISTS {
            if signal_existing {
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(handle);
            }
            CloseHandle(handle);
            return None;
        }
        Some(InstanceGuard { handle: handle as usize })
    }
}

impl InstanceGuard {
    /// Aguarda sinais de novas aberturas (0% CPU) e chama `on_show` para trazer a janela à frente.
    pub fn listen<F: Fn() + Send + 'static>(self, on_show: F) {
        if self.handle == 0 {
            return;
        }
        let raw = self.handle;
        std::thread::spawn(move || {
            let h = raw as *mut c_void;
            loop {
                let res = unsafe { WaitForSingleObject(h, INFINITE) };
                if res != 0 {
                    break;
                }
                on_show();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
    use std::time::Duration;

    #[test]
    fn signals_existing_instance() {
        let name = format!("Local\\VONRYX_TEST_SI_{}", std::process::id());
        let guard = acquire(&name, true).expect("primeira instância deve adquirir");
        let hits = Arc::new(AtomicUsize::new(0));
        let h2 = hits.clone();
        guard.listen(move || {
            h2.fetch_add(1, Ordering::SeqCst);
        });

        // Segunda chamada deve retornar None e sinalizar a primeira
        assert!(acquire(&name, true).is_none());
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }
}
