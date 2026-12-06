//! Ajustes seguros do Windows com backup automático e reversão garantida.
//!
//! Apenas configurações reversíveis do Windows são automatizadas aqui:
//! - Plano de energia (`power_plan`)
//! - Modo de Jogo do Windows (`game_mode`)
//! - Gravação em segundo plano do Xbox Game Bar (`game_dvr`)
//! - Agendamento de GPU acelerado por hardware / HAGS (`hags`, requer reinicialização)
//! - Taxa de atualização máxima nativa do monitor (`refresh`)
//!
//! Itens de BIOS (XMP/DOCP, ReBAR/SAM), hardware e segurança (VBS/HVCI) continuam
//! apenas guiados passo a passo por segurança.

use crate::diagnostics::{self, Diagnosis};
use crate::store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use winreg::enums::*;
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const HIGH_PERF_GUID: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
const BALANCED_GUID: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";

/// IDs de verificações que podem ser aplicadas com 1 clique pelo VONRYX.
pub const FIXABLE_IDS: &[&str] = &["power_plan", "game_mode", "game_dvr", "hags", "refresh"];

pub fn is_fixable(id: &str) -> bool {
    FIXABLE_IDS.contains(&id)
}

pub fn requires_reboot(id: &str) -> bool {
    id == "hags"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackupPayload {
    PowerPlan {
        guid: String,
    },
    RegDwordHkcu {
        entries: Vec<RegDwordBackup>,
    },
    RegDwordHklm {
        path: String,
        name: String,
        previous: Option<u32>,
    },
    DisplayRefresh {
        width: u32,
        height: u32,
        bpp: u32,
        previous_hz: u32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegDwordBackup {
    pub path: String,
    pub name: String,
    pub previous: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TweakBackup {
    pub id: String,
    pub title: String,
    pub applied_at: String,
    pub previous_summary: String,
    pub applied_summary: String,
    pub requires_reboot: bool,
    pub payload: BackupPayload,
}

#[derive(Debug, Clone, Serialize)]
pub struct TweakOutcome {
    pub diagnosis: Diagnosis,
    pub applied: Vec<TweakBackup>,
    pub message: String,
    pub requires_reboot: bool,
}

pub type BackupStore = BTreeMap<String, TweakBackup>;

pub fn list_applied() -> Vec<TweakBackup> {
    let mut list: Vec<TweakBackup> = store::load_tweaks_backup().into_values().collect();
    list.sort_by(|a, b| b.applied_at.cmp(&a.applied_at));
    list
}

// ---------- Helpers de Registro ----------

fn read_reg_dword(root: winreg::HKEY, path: &str, name: &str) -> Option<u32> {
    RegKey::predef(root).open_subkey(path).ok()?.get_value::<u32, _>(name).ok()
}

fn write_hkcu_dword(path: &str, name: &str, value: Option<u32>) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    match value {
        Some(v) => {
            let (key, _) = hkcu.create_subkey(path).map_err(|e| format!("Falha ao abrir chave {path}: {e}"))?;
            key.set_value(name, &v).map_err(|e| format!("Falha ao gravar {name}: {e}"))
        }
        None => {
            if let Ok(key) = hkcu.open_subkey_with_flags(path, KEY_SET_VALUE) {
                let _ = key.delete_value(name);
            }
            Ok(())
        }
    }
}

fn write_hklm_dword(path: &str, name: &str, value: Option<u32>) -> Result<(), String> {
    if crate::capture::elevated() {
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        return match value {
            Some(v) => {
                let (key, _) = hklm
                    .create_subkey(path)
                    .map_err(|e| format!("Falha ao abrir HKLM\\{path}: {e}"))?;
                key.set_value(name, &v).map_err(|e| format!("Falha ao gravar {name}: {e}"))
            }
            None => {
                if let Ok(key) = hklm.open_subkey_with_flags(path, KEY_SET_VALUE) {
                    let _ = key.delete_value(name);
                }
                Ok(())
            }
        };
    }

    // Sem elevação: pede 1 clique no UAC diretamente para reg.exe via Win32 ShellExecuteExW (sem PowerShell)
    let full = format!("HKLM\\{path}");
    let args: Vec<String> = match value {
        Some(v) => vec![
            "add".into(),
            full,
            "/v".into(),
            name.into(),
            "/t".into(),
            "REG_DWORD".into(),
            "/d".into(),
            v.to_string(),
            "/f".into(),
        ],
        None => vec!["delete".into(), full, "/v".into(), name.into(), "/f".into()],
    };
    let code = crate::win_elevate::run_elevated(std::path::Path::new("reg.exe"), &args, true)?;
    if code != 0 {
        return Err(format!("Falha ao alterar o Registro do Windows (código {code})"));
    }
    let after = read_reg_dword(HKEY_LOCAL_MACHINE, path, name);
    if after != value {
        return Err("Não foi possível confirmar a alteração no Registro do Windows".into());
    }
    Ok(())
}

// ---------- Helpers de Display (user32.dll) ----------

#[repr(C)]
#[derive(Clone, Copy)]
struct DevModeW {
    dm_device_name: [u16; 32],
    dm_spec_version: u16,
    dm_driver_version: u16,
    dm_size: u16,
    dm_driver_extra: u16,
    dm_fields: u32,
    dm_position_x: i32,
    dm_position_y: i32,
    dm_display_orientation: u32,
    dm_display_fixed_output: u32,
    dm_color: i16,
    dm_duplex: i16,
    dm_y_resolution: i16,
    dm_tt_option: i16,
    dm_collate: i16,
    dm_form_name: [u16; 32],
    dm_log_pixels: u16,
    dm_bits_per_pel: u32,
    dm_pels_width: u32,
    dm_pels_height: u32,
    dm_display_flags: u32,
    dm_display_frequency: u32,
    dm_icm_method: u32,
    dm_icm_intent: u32,
    dm_media_type: u32,
    dm_dither_type: u32,
    dm_reserved1: u32,
    dm_reserved2: u32,
    dm_panning_width: u32,
    dm_panning_height: u32,
}

impl Default for DevModeW {
    fn default() -> Self {
        let mut dm: Self = unsafe { std::mem::zeroed() };
        dm.dm_size = std::mem::size_of::<Self>() as u16;
        dm
    }
}

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumDisplaySettingsW(lpsz_device_name: *const u16, i_mode_num: u32, lp_dev_mode: *mut DevModeW) -> i32;
    fn ChangeDisplaySettingsW(lp_dev_mode: *mut DevModeW, dw_flags: u32) -> i32;
}

const ENUM_CURRENT_SETTINGS: u32 = u32::MAX;
const DM_BITSPERPEL: u32 = 0x0004_0000;
const DM_PELSWIDTH: u32 = 0x0008_0000;
const DM_PELSHEIGHT: u32 = 0x0010_0000;
const DM_DISPLAYFREQUENCY: u32 = 0x0040_0000;
const CDS_UPDATEREGISTRY: u32 = 0x0000_0001;
const CDS_TEST: u32 = 0x0000_0002;
const DISP_CHANGE_SUCCESSFUL: i32 = 0;

fn current_display_mode() -> Result<DevModeW, String> {
    let mut dm = DevModeW::default();
    let ok = unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) };
    if ok == 0 {
        return Err("Não foi possível ler o modo atual do monitor".into());
    }
    Ok(dm)
}

/// Retorna a taxa de atualização ativa do monitor principal em Hz (ex.: 60, 144, 200, 240, 360).
pub fn current_refresh_hz() -> u32 {
    current_display_mode()
        .map(|dm| dm.dm_display_frequency)
        .ok()
        .filter(|&hz| (30..=1000).contains(&hz))
        .unwrap_or(60)
}

fn max_refresh_for_current_mode(cur: &DevModeW) -> u32 {
    let mut best = cur.dm_display_frequency;
    let mut idx: u32 = 0;
    loop {
        let mut dm = DevModeW::default();
        let ok = unsafe { EnumDisplaySettingsW(std::ptr::null(), idx, &mut dm) };
        if ok == 0 {
            break;
        }
        idx += 1;
        if dm.dm_pels_width == cur.dm_pels_width
            && dm.dm_pels_height == cur.dm_pels_height
            && dm.dm_bits_per_pel == cur.dm_bits_per_pel
            && dm.dm_display_frequency > best
            && dm.dm_display_frequency <= 1000
        {
            best = dm.dm_display_frequency;
        }
    }
    best
}

fn set_display_refresh(width: u32, height: u32, bpp: u32, target_hz: u32) -> Result<(), String> {
    let mut dm = current_display_mode()?;
    dm.dm_pels_width = width;
    dm.dm_pels_height = height;
    dm.dm_bits_per_pel = bpp;
    dm.dm_display_frequency = target_hz;
    dm.dm_fields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY;

    let test = unsafe { ChangeDisplaySettingsW(&mut dm, CDS_TEST) };
    if test != DISP_CHANGE_SUCCESSFUL {
        return Err(format!("O monitor recusou o modo {width}x{height} @ {target_hz} Hz (código {test})"));
    }
    let res = unsafe { ChangeDisplaySettingsW(&mut dm, CDS_UPDATEREGISTRY) };
    if res != DISP_CHANGE_SUCCESSFUL {
        return Err(format!("Falha ao aplicar {target_hz} Hz (código {res})"));
    }
    Ok(())
}

// ---------- Helpers de PowerCfg ----------

fn active_power_scheme() -> (String, String) {
    let out = Command::new("powercfg")
        .arg("/getactivescheme")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let guid = out
        .split_whitespace()
        .find(|w| w.len() == 36 && w.matches('-').count() == 4)
        .unwrap_or_default()
        .to_lowercase();
    let name = out
        .split('(')
        .nth(1)
        .and_then(|x| x.split(')').next())
        .unwrap_or_default()
        .trim()
        .to_string();
    (guid, name)
}

fn set_power_scheme(guid: &str) -> bool {
    Command::new("powercfg")
        .args(["/setactive", guid])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Ativa Alto Desempenho temporariamente enquanto um jogo otimizado está rodando,
/// retornando o GUID anterior caso tenha sido alterado (para restauração automática ao sair).
pub fn enter_game_power_boost() -> Option<String> {
    let (prev_guid, prev_name) = active_power_scheme();
    if prev_guid.is_empty() {
        return None;
    }
    let name_low = prev_name.to_lowercase();
    let already_high = prev_guid.eq_ignore_ascii_case(HIGH_PERF_GUID)
        || prev_guid.eq_ignore_ascii_case("e9a42b02-d5df-448d-aa00-03f14749eb61")
        || name_low.contains("alto desempenho")
        || name_low.contains("high performance")
        || name_low.contains("desempenho máximo")
        || name_low.contains("ultimate");
    if already_high {
        return None;
    }
    if set_power_scheme(HIGH_PERF_GUID) {
        Some(prev_guid)
    } else {
        None
    }
}

pub fn restore_power_scheme(guid: &str) {
    if !guid.is_empty() {
        let _ = set_power_scheme(guid);
    }
}

// ---------- Aplicar 1 ajuste ----------

fn apply_one_raw(id: &str, backups: &mut BackupStore) -> Result<(String, bool), String> {
    let now = chrono::Local::now().to_rfc3339();
    match id {
        "power_plan" => {
            let (prev_guid, prev_name) = active_power_scheme();
            if prev_guid.is_empty() {
                return Err("Não foi possível identificar o plano de energia atual".into());
            }
            let (target_label, ok) = if set_power_scheme(HIGH_PERF_GUID) {
                ("Alto desempenho", true)
            } else if set_power_scheme(BALANCED_GUID) {
                ("Equilibrado", true)
            } else {
                ("", false)
            };
            if !ok {
                return Err("Não foi possível ativar o plano Alto desempenho nem Equilibrado".into());
            }
            backups.entry(id.into()).or_insert_with(|| TweakBackup {
                id: id.into(),
                title: "Plano de energia".into(),
                applied_at: now,
                previous_summary: if prev_name.is_empty() { prev_guid.clone() } else { prev_name },
                applied_summary: target_label.into(),
                requires_reboot: false,
                payload: BackupPayload::PowerPlan { guid: prev_guid },
            });
            Ok(("Desempenho de energia otimizado para jogos".into(), false))
        }
        "game_mode" => {
            let path = "Software\\Microsoft\\GameBar";
            let name = "AutoGameModeEnabled";
            let prev = read_reg_dword(HKEY_CURRENT_USER, path, name);
            write_hkcu_dword(path, name, Some(1))?;
            backups.entry(id.into()).or_insert_with(|| TweakBackup {
                id: id.into(),
                title: "Modo de Jogo do Windows".into(),
                applied_at: now,
                previous_summary: match prev {
                    Some(0) => "Desativado".into(),
                    Some(1) => "Ativado".into(),
                    _ => "Padrão do Windows".into(),
                },
                applied_summary: "Ativado".into(),
                requires_reboot: false,
                payload: BackupPayload::RegDwordHkcu {
                    entries: vec![RegDwordBackup {
                        path: path.into(),
                        name: name.into(),
                        previous: prev,
                    }],
                },
            });
            Ok(("Prioridade para jogos ativada".into(), false))
        }
        "game_dvr" => {
            let p1 = "Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR";
            let n1 = "AppCaptureEnabled";
            let p2 = "System\\GameConfigStore";
            let n2 = "GameDVR_Enabled";
            let prev1 = read_reg_dword(HKEY_CURRENT_USER, p1, n1);
            let prev2 = read_reg_dword(HKEY_CURRENT_USER, p2, n2);
            write_hkcu_dword(p1, n1, Some(0))?;
            write_hkcu_dword(p2, n2, Some(0))?;
            backups.entry(id.into()).or_insert_with(|| TweakBackup {
                id: id.into(),
                title: "Gravação em segundo plano do Xbox Game Bar".into(),
                applied_at: now,
                previous_summary: if prev1 == Some(1) || prev2 == Some(1) {
                    "Ligada".into()
                } else {
                    "Padrão do Windows".into()
                },
                applied_summary: "Desligada".into(),
                requires_reboot: false,
                payload: BackupPayload::RegDwordHkcu {
                    entries: vec![
                        RegDwordBackup { path: p1.into(), name: n1.into(), previous: prev1 },
                        RegDwordBackup { path: p2.into(), name: n2.into(), previous: prev2 },
                    ],
                },
            });
            Ok(("Recursos em segundo plano otimizados".into(), false))
        }
        "hags" => {
            let path = "SYSTEM\\CurrentControlSet\\Control\\GraphicsDrivers";
            let name = "HwSchMode";
            let prev = read_reg_dword(HKEY_LOCAL_MACHINE, path, name);
            write_hklm_dword(path, name, Some(2))?;
            backups.entry(id.into()).or_insert_with(|| TweakBackup {
                id: id.into(),
                title: "Agendamento de GPU acelerado por hardware (HAGS)".into(),
                applied_at: now,
                previous_summary: match prev {
                    Some(1) => "Desativado".into(),
                    Some(2) => "Ativado".into(),
                    _ => "Padrão do sistema".into(),
                },
                applied_summary: "Ativado (após reiniciar)".into(),
                requires_reboot: true,
                payload: BackupPayload::RegDwordHklm {
                    path: path.into(),
                    name: name.into(),
                    previous: prev,
                },
            });
            Ok(("Aceleração gráfica otimizada — reinicie o PC para entrar em vigor".into(), true))
        }
        "refresh" => {
            let cur = current_display_mode()?;
            let max_hz = max_refresh_for_current_mode(&cur);
            if max_hz <= cur.dm_display_frequency {
                return Err(format!("O monitor já está na taxa máxima ({} Hz)", cur.dm_display_frequency));
            }
            set_display_refresh(cur.dm_pels_width, cur.dm_pels_height, cur.dm_bits_per_pel, max_hz)?;
            backups.entry(id.into()).or_insert_with(|| TweakBackup {
                id: id.into(),
                title: "Taxa de atualização do monitor".into(),
                applied_at: now,
                previous_summary: format!("{} Hz", cur.dm_display_frequency),
                applied_summary: format!("{max_hz} Hz"),
                requires_reboot: false,
                payload: BackupPayload::DisplayRefresh {
                    width: cur.dm_pels_width,
                    height: cur.dm_pels_height,
                    bpp: cur.dm_bits_per_pel,
                    previous_hz: cur.dm_display_frequency,
                },
            });
            Ok((format!("Monitor ajustado para {max_hz} Hz ({}x{})", cur.dm_pels_width, cur.dm_pels_height), false))
        }
        _ => Err("Este item não suporta aplicação automática (ajuste manual por segurança)".into()),
    }
}

fn revert_one_raw(backup: &TweakBackup) -> Result<bool, String> {
    match &backup.payload {
        BackupPayload::PowerPlan { guid } => {
            if !set_power_scheme(guid) {
                return Err(format!("Não foi possível restaurar o plano de energia ({guid})"));
            }
            Ok(false)
        }
        BackupPayload::RegDwordHkcu { entries } => {
            for e in entries {
                write_hkcu_dword(&e.path, &e.name, e.previous)?;
            }
            Ok(false)
        }
        BackupPayload::RegDwordHklm { path, name, previous } => {
            write_hklm_dword(path, name, *previous)?;
            Ok(true)
        }
        BackupPayload::DisplayRefresh { width, height, bpp, previous_hz } => {
            set_display_refresh(*width, *height, *bpp, *previous_hz)?;
            Ok(false)
        }
    }
}

// ---------- API pública usada pelos comandos Tauri ----------

pub fn apply_tweak(id: &str) -> Result<TweakOutcome, String> {
    let mut backups = store::load_tweaks_backup();
    let (msg, reboot) = apply_one_raw(id, &mut backups)?;
    store::save_tweaks_backup(&backups)?;
    let diagnosis = diagnostics::run()?;
    let _ = store::save_diagnosis(&diagnosis);
    Ok(TweakOutcome {
        diagnosis,
        applied: list_applied(),
        message: msg,
        requires_reboot: reboot,
    })
}

pub fn apply_all_safe() -> Result<TweakOutcome, String> {
    let diag = diagnostics::run()?;
    let targets: Vec<String> = diag
        .checks
        .iter()
        .filter(|c| c.status == "problema" && is_fixable(&c.id))
        .map(|c| c.id.clone())
        .collect();
    if targets.is_empty() {
        return Err("Nenhum ajuste automático do Windows pendente".into());
    }
    let mut backups = store::load_tweaks_backup();
    let mut applied_count = 0usize;
    let mut reboot = false;
    let mut errors: Vec<String> = Vec::new();
    for id in &targets {
        match apply_one_raw(id, &mut backups) {
            Ok((_, rb)) => {
                applied_count += 1;
                reboot |= rb;
            }
            Err(e) => errors.push(format!("{id}: {e}")),
        }
    }
    store::save_tweaks_backup(&backups)?;
    let diagnosis = diagnostics::run()?;
    let _ = store::save_diagnosis(&diagnosis);
    if applied_count == 0 {
        return Err(errors.join(" · "));
    }
    let mut message = format!(
        "{applied_count} {} aplicada(s) no Windows",
        if applied_count == 1 { "otimização" } else { "otimizações" }
    );
    if reboot {
        message.push_str(" (reinicie o PC para concluir)");
    }
    if !errors.is_empty() {
        message.push_str(&format!(" · {} falhou", errors.len()));
    }
    Ok(TweakOutcome {
        diagnosis,
        applied: list_applied(),
        message,
        requires_reboot: reboot,
    })
}

pub fn revert_tweak(id: &str) -> Result<TweakOutcome, String> {
    let mut backups = store::load_tweaks_backup();
    let backup = backups
        .get(id)
        .cloned()
        .ok_or("Nenhum backup encontrado para este ajuste")?;
    let reboot = revert_one_raw(&backup)?;
    backups.remove(id);
    store::save_tweaks_backup(&backups)?;
    let diagnosis = diagnostics::run()?;
    let _ = store::save_diagnosis(&diagnosis);
    let message = if reboot {
        "Configuração original restaurada (reinicie o PC para concluir)".into()
    } else {
        "Configuração original restaurada com sucesso".into()
    };
    Ok(TweakOutcome {
        diagnosis,
        applied: list_applied(),
        message,
        requires_reboot: reboot,
    })
}

pub fn revert_all() -> Result<TweakOutcome, String> {
    let mut backups = store::load_tweaks_backup();
    if backups.is_empty() {
        return Err("Nenhum ajuste aplicado para reverter".into());
    }
    let ids: Vec<String> = backups.keys().cloned().collect();
    let mut reverted = 0usize;
    let mut reboot = false;
    let mut errors = Vec::new();
    for id in ids {
        if let Some(b) = backups.get(&id).cloned() {
            match revert_one_raw(&b) {
                Ok(rb) => {
                    backups.remove(&id);
                    reverted += 1;
                    reboot |= rb;
                }
                Err(e) => errors.push(format!("{}: {e}", b.title)),
            }
        }
    }
    store::save_tweaks_backup(&backups)?;
    let diagnosis = diagnostics::run()?;
    let _ = store::save_diagnosis(&diagnosis);
    if reverted == 0 {
        return Err(errors.join(" · "));
    }
    let mut message = format!(
        "{reverted} {} revertido(s) ao estado original",
        if reverted == 1 { "ajuste" } else { "ajustes" }
    );
    if reboot {
        message.push_str(" (reinicie o PC para concluir)");
    }
    Ok(TweakOutcome {
        diagnosis,
        applied: list_applied(),
        message,
        requires_reboot: reboot,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devmodew_layout_matches_win32() {
        assert_eq!(std::mem::size_of::<DevModeW>(), 220);
    }

    #[test]
    fn reads_current_and_max_display_refresh() {
        let cur = current_display_mode().expect("EnumDisplaySettingsW deve ler o modo atual");
        let max_hz = max_refresh_for_current_mode(&cur);
        assert!(cur.dm_pels_width >= 640);
        assert!(cur.dm_pels_height >= 480);
        assert!(cur.dm_display_frequency >= 30);
        assert!(max_hz >= cur.dm_display_frequency);
    }

    #[test]
    fn only_safe_windows_checks_are_fixable() {
        assert!(is_fixable("power_plan"));
        assert!(is_fixable("game_mode"));
        assert!(is_fixable("game_dvr"));
        assert!(is_fixable("hags"));
        assert!(is_fixable("refresh"));
        // BIOS / hardware / segurança continuam manuais
        assert!(!is_fixable("ram_xmp"));
        assert!(!is_fixable("rebar"));
        assert!(!is_fixable("hvci"));
        assert!(!is_fixable("ram_dual"));
    }
}
