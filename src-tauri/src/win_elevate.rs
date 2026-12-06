//! Elevação nativa via Win32 `ShellExecuteExW("runas")` — sem PowerShell nem scripts temporários.
//!
//! Evita falsos positivos comportamentais do Windows Defender (`Behavior:Win32/Execution.A!ml`)
//! causados por chamadas ocultas a `powershell.exe -ExecutionPolicy Bypass`.

use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

const SEE_MASK_NOCLOSEPROCESS: u32 = 0x0000_0040;
const SEE_MASK_NOASYNC: u32 = 0x0000_0100;
const SW_HIDE: i32 = 0;
const INFINITE: u32 = 0xFFFF_FFFF;

#[repr(C)]
struct ShellExecuteInfoW {
    cb_size: u32,
    f_mask: u32,
    hwnd: isize,
    lp_verb: *const u16,
    lp_file: *const u16,
    lp_parameters: *const u16,
    lp_directory: *const u16,
    n_show: i32,
    h_inst_app: isize,
    lp_id_list: *mut c_void,
    lp_class: *const u16,
    hkey_class: isize,
    dw_hot_key: u32,
    h_icon_or_monitor: *mut c_void,
    h_process: *mut c_void,
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteExW(p_exec_info: *mut ShellExecuteInfoW) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn WaitForSingleObject(h_handle: *mut c_void, dw_milliseconds: u32) -> u32;
    fn GetExitCodeProcess(h_process: *mut c_void, lp_exit_code: *mut u32) -> i32;
    fn CloseHandle(h_object: *mut c_void) -> i32;
    fn GetLastError() -> u32;
}

fn to_wide_z(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// Formata uma lista de argumentos segundo as regras de escape de linha de comando Win32 (`CommandLineToArgvW`).
pub fn quote_win32_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| quote_single_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

fn quote_single_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c == ' ' || c == '\t' || c == '"') {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

/// Executa `exe` com elevação UAC (`runas`) via Win32 `ShellExecuteExW`.
/// - Se `wait == true`, aguarda o término do processo e retorna `Ok(exit_code)`.
/// - Se `wait == false`, retorna `Ok(0)` assim que o processo elevado iniciar.
/// - Se o usuário cancelar o UAC (`ERROR_CANCELLED = 1223`), retorna `Err(...)`.
pub fn run_elevated(exe: &Path, args: &[String], wait: bool) -> Result<u32, String> {
    let verb = to_wide_z(OsStr::new("runas"));
    let file = to_wide_z(exe.as_os_str());
    let params_str = quote_win32_args(args);
    let params = to_wide_z(OsStr::new(&params_str));

    let mut info = ShellExecuteInfoW {
        cb_size: std::mem::size_of::<ShellExecuteInfoW>() as u32,
        f_mask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: 0,
        lp_verb: verb.as_ptr(),
        lp_file: file.as_ptr(),
        lp_parameters: if params_str.is_empty() {
            std::ptr::null()
        } else {
            params.as_ptr()
        },
        lp_directory: std::ptr::null(),
        n_show: SW_HIDE,
        h_inst_app: 0,
        lp_id_list: std::ptr::null_mut(),
        lp_class: std::ptr::null(),
        hkey_class: 0,
        dw_hot_key: 0,
        h_icon_or_monitor: std::ptr::null_mut(),
        h_process: std::ptr::null_mut(),
    };

    let ok = unsafe { ShellExecuteExW(&mut info) };
    if ok == 0 {
        let code = unsafe { GetLastError() };
        if code == 1223 {
            return Err("Permissão de administrador cancelada pelo usuário".into());
        }
        return Err(format!("Falha ao solicitar permissão de administrador (código {code})"));
    }

    let mut exit_code: u32 = 0;
    if !info.h_process.is_null() {
        if wait {
            unsafe {
                WaitForSingleObject(info.h_process, INFINITE);
                let _ = GetExitCodeProcess(info.h_process, &mut exit_code);
            }
        }
        unsafe {
            let _ = CloseHandle(info.h_process);
        }
    }
    Ok(exit_code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shellexecuteinfow_size_matches_win64() {
        assert_eq!(std::mem::size_of::<ShellExecuteInfoW>(), 112);
    }

    #[test]
    fn quote_win32_args_handles_spaces_quotes_and_trailing_backslashes() {
        let args = vec![
            "/Create".to_string(),
            "/TR".to_string(),
            r#""C:\Program Files\VONRYX\vonryx.exe" --minimized"#.to_string(),
            r"C:\Users\O'Brien\Folder\".to_string(),
        ];
        let q = quote_win32_args(&args);
        assert_eq!(
            q,
            r#"/Create /TR "\"C:\Program Files\VONRYX\vonryx.exe\" --minimized" C:\Users\O'Brien\Folder\"#
        );

        let spaced_bs = vec![r"C:\Program Files\Test\".to_string()];
        assert_eq!(quote_win32_args(&spaced_bs), r#""C:\Program Files\Test\\""#);
    }
}
