//! Sistema nativo de logs locais rotativos e captura de panics/crashes do VONRYX.
//!
//! Grava em `%LOCALAPPDATA%\VONRYX\logs\vonryx.log` (rotação automática em 2 MB,
//! mantendo até 3 arquivos: `vonryx.log`, `vonryx.1.log`, `vonryx.2.log`).

use crate::store;
use chrono::Local;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ROTATIONS: usize = 2;

static LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn lock() -> &'static Mutex<()> {
    LOG_LOCK.get_or_init(|| Mutex::new(()))
}

pub fn logs_dir() -> PathBuf {
    store::dir("logs")
}

pub fn log_path() -> PathBuf {
    logs_dir().join("vonryx.log")
}

fn rotate_if_needed(path: &PathBuf) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if meta.len() < MAX_LOG_BYTES {
        return;
    }
    let dir = logs_dir();
    for i in (1..=MAX_ROTATIONS).rev() {
        let dst = dir.join(format!("vonryx.{i}.log"));
        let src = if i == 1 {
            path.clone()
        } else {
            dir.join(format!("vonryx.{}.log", i - 1))
        };
        if src.exists() {
            let _ = fs::remove_file(&dst);
            let _ = fs::rename(&src, &dst);
        }
    }
}

pub fn write_line(level: &str, scope: &str, msg: &str) {
    let _g = match lock().lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    let path = log_path();
    rotate_if_needed(&path);
    let ts = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    let clean = msg.replace('\r', " ").replace('\n', " | ");
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{ts}] [{level}] [{scope}] {clean}");
    }
}

pub fn info(scope: &str, msg: impl AsRef<str>) {
    write_line("INFO", scope, msg.as_ref());
}

pub fn warn(scope: &str, msg: impl AsRef<str>) {
    write_line("WARN", scope, msg.as_ref());
}

pub fn error(scope: &str, msg: impl AsRef<str>) {
    write_line("ERROR", scope, msg.as_ref());
}

/// Registra um `std::panic::set_hook` global para capturar qualquer crash/panic com backtrace no log.
pub fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".into());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "panic sem mensagem textual".into()
        };
        let bt = std::backtrace::Backtrace::force_capture();
        write_line(
            "PANIC",
            "CRASH",
            &format!("thread={thread} at {loc} :: {payload}\n{bt}"),
        );
        prev(info);
    }));
}

/// Retorna as últimas `max_lines` linhas do log atual para cópia rápida de suporte.
pub fn read_recent(max_lines: usize) -> String {
    let _g = match lock().lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    let path = log_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        return String::from("(nenhum log registrado ainda)");
    };
    let lines: Vec<&str> = raw.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_reads_recent_log_lines() {
        info("TEST", "linha_teste_logger_vonryx");
        let recent = read_recent(20);
        assert!(recent.contains("linha_teste_logger_vonryx"));
    }
}
