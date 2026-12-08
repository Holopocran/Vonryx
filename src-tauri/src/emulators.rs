//! Detecção automática de emuladores, ROMs/ISOs de console e jogos portáteis/locais:
//! - PCSX2 (PS2): `PCSX2.ini` (`RecursivePaths`/`Paths`) + pastas locais/portáteis (`.iso`, `.chd`, `.cso`)
//! - RPCS3 (PS3): `dev_hdd0/game/*/PARAM.SFO` + `USRDIR/EBOOT.BIN` + ISOs PS3 (`PS3VOLUME` / `PS3_DISC.SFB`)
//! - shadPS4 (PS4 — Bloodborne, etc.): `config.toml` / `qt_config.ini` + `sce_sys/param.sfo` + `eboot.bin` + ISOs PS4
//! - Cemu (Wii U): `settings.xml` (`<GamePaths>`) + pastas locais (`.wua`, `.wux`, `.wud`, `code/*.rpx`)
//! - Nintendo Switch (Eden, Yuzu, Citron, Sudachi, Ryujinx): `qt-config.ini` / `Config.json` + `.nsp`/`.xci`
//! - Dolphin (GC/Wii), PPSSPP (PSP), DuckStation (PS1), Xenia (Xbox 360)
//! - Jogos portáteis / standalone PC em pastas locais (`Games`, `Jogos`, `Torrents\Jogos` + pastas extras configuradas)
//!
//! 100% somente leitura, sem PowerShell e sem dependências externas.

use crate::games::Game;
use crate::library_sync::norm_title_key;
use crate::store::LibraryIntegrationsConfig;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscPlatform {
    Ps2,
    Ps3,
    Ps4,
    Psp,
    GcWii,
    PcSetup,
    Unknown,
}

#[derive(Debug, Default)]
struct FoundEmulators {
    pcsx2: Option<PathBuf>,
    rpcs3: Option<PathBuf>,
    shadps4: Option<PathBuf>,
    cemu: Option<PathBuf>,
    switch_emu: Option<(String, PathBuf)>, // ("Eden"|"Yuzu"|"Citron"|"Sudachi"|"Ryujinx", exe)
    dolphin: Option<PathBuf>,
    ppsspp: Option<PathBuf>,
    duckstation: Option<PathBuf>,
    xenia: Option<PathBuf>,
    pcsx2_dirs: Vec<PathBuf>,
    rpcs3_roots: Vec<PathBuf>,
    shadps4_dirs: Vec<PathBuf>,
    cemu_dirs: Vec<PathBuf>,
    switch_dirs: Vec<PathBuf>,
}

const SKIP_DIRS: &[&str] = &[
    "$recycle.bin",
    "system volume information",
    "windows",
    "program files",
    "program files (x86)",
    "node_modules",
    ".git",
    "__pycache__",
    "cache",
    "shadercache",
    "shader cache",
    "textures",
    "bios",
    "ps2_bios",
    "memcards",
    "sstates",
    "snaps",
    "videos",
    "captures",
    "logs",
    "old_logs",
    "crash_dumps",
    "translations",
    "qtplugins",
    "launcher_runtime",
    "resources",
    "inputprofiles",
    "inputconfigs",
    "guiconfigs",
    "graphicpacks",
    "controllerprofiles",
    "gameprofiles",
    "cheats",
    "patches",
    "covers",
    "icons",
    "amiibo",
    "keys",
    "load",
    "dump",
    "mlc01",
    "dev_flash",
    "dev_hdd1",
    "dev_usb000",
    "_commonredist",
    "redist",
    "directx",
    "artbookost",
    "erd_artbookost",
    "advguide",
    "soundtrack",
    "dlc",
    "update",
    "updates",
    "mod",
    "mods",
    "tradução pt-br",
    "traducao",
    "controle_mouse_teclado",
    "zelda-on-pc-source",
    "hd de jogos aliexpress - xerife tech",
    "brand-kit",
    "relatorio-otimizacao",
];

fn should_skip_dir(name_low: &str) -> bool {
    name_low.starts_with('.')
        || name_low == "dev_hdd0"
        || (name_low.len() == 4 && name_low.chars().all(|c| c.is_ascii_digit()))
        || SKIP_DIRS.iter().any(|s| name_low == *s)
}

/// Retorna todas as unidades fixas locais do Windows (`C:\`, `D:\`, ...) via `GetDriveTypeW` (rápido, ignora rede/CD).
fn fixed_drives() -> Vec<PathBuf> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLogicalDrives() -> u32;
        fn GetDriveTypeW(lp_root_path_name: *const u16) -> u32;
    }
    const DRIVE_FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        let kind = unsafe { GetDriveTypeW(wide.as_ptr()) };
        if kind == DRIVE_FIXED {
            out.push(PathBuf::from(root));
        }
    }
    out
}

/// Raízes padrão de jogos/emuladores + pastas extras configuradas pelo usuário.
fn scan_roots(cfg: &LibraryIntegrationsConfig) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |p: PathBuf| {
        if !p.is_dir() {
            return;
        }
        let key = p.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string();
        if seen.insert(key) {
            roots.push(p);
        }
    };

    // 1. Pastas configuradas explicitamente pelo usuário têm prioridade
    for dir in &cfg.custom_scan_dirs {
        let clean = dir.trim().trim_matches('"');
        if !clean.is_empty() {
            push(PathBuf::from(clean));
        }
    }

    // 2. Raízes comuns em discos fixos locais
    const COMMON_SUBS: &[&str] = &[
        "Games",
        "Jogos",
        "Emulators",
        "Emuladores",
        "ROMs",
        "CEMU",
        "RPCS3",
        "PCSX2",
        "shadPS4",
        r"Torrents\Jogos",
        r"Torrents\Games",
    ];
    for drv in fixed_drives() {
        for sub in COMMON_SUBS {
            push(drv.join(sub));
        }
    }

    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(profile);
        for sub in ["Games", "Jogos", "Emulators", "Emuladores", "ROMs"] {
            push(p.join(sub));
        }
    }
    roots
}

/// Limpa nome de arquivo/pasta de ROM, ISO ou jogo portátil para exibição e busca de metadados.
pub fn clean_game_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    // Remove prefixo comum de atalho/launcher ("JOGAR - ...")
    for pref in ["JOGAR - ", "Jogar - ", "Play - ", "PLAY - "] {
        if let Some(rest) = s.strip_prefix(pref) {
            s = rest.trim().to_string();
        }
    }
    // Remove extensão conhecida se ainda estiver presente
    for ext in [
        ".iso", ".chd", ".cso", ".gz", ".bin", ".nsp", ".xci", ".nca", ".wua", ".wux", ".wud",
        ".rpx", ".rvz", ".gcz", ".wbfs", ".pbp", ".xex", ".exe",
    ] {
        if s.to_lowercase().ends_with(ext) {
            s.truncate(s.len() - ext.len());
            break;
        }
    }
    // Substitui underscores por espaço quando não há espaços ou em "Simpsons_ Hit & Run", e remove símbolos ™/®
    s = s.replace('_', " ").replace(['™', '®'], "");
    // Remove blocos entre colchetes `[BCUS98174]`, `[018fcc923d8d0000]`, `[DODI Repack]`, `[USA]`
    let mut out = String::with_capacity(s.len());
    let mut depth_sq = 0usize;
    for ch in s.chars() {
        match ch {
            '[' => depth_sq += 1,
            ']' => depth_sq = depth_sq.saturating_sub(1),
            _ if depth_sq == 0 => out.push(ch),
            _ => {}
        }
    }
    s = out;

    // Remove blocos entre parênteses que são tags de região/idioma/port: (BR), (USA), (Europe), (port), (En,Fr,...)
    let mut out2 = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '(' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == ')') {
                let inner: String = chars[i + 1..i + 1 + rel_end].iter().collect();
                let low = inner.trim().to_lowercase();
                let is_tag = matches!(
                    low.as_str(),
                    "br" | "pt-br"
                        | "ptbr"
                        | "usa"
                        | "us"
                        | "eur"
                        | "eu"
                        | "europe"
                        | "jpn"
                        | "japan"
                        | "world"
                        | "port"
                        | "repack"
                        | "hd"
                        | "4k"
                        | "ps2"
                        | "ps3"
                        | "ps4"
                        | "switch"
                        | "wii u"
                        | "gog"
                        | "steam"
                ) || low.starts_with("en,")
                    || low.starts_with("rev ")
                    || low.starts_with("v1.")
                    || low.starts_with("v0.")
                    || low.starts_with("disc ");
                if is_tag {
                    i += rel_end + 2;
                    continue;
                }
            }
        }
        out2.push(chars[i]);
        i += 1;
    }
    s = out2;

    // Remove sufixos de release/repack/versão/idioma
    let strip_patterns = [
        " - br",
        "-br",
        " br hd+ 4k",
        " hd+ 4k",
        " pt-br",
        " ptbr",
        " - rune",
        " - p2p",
        " - dodi repack",
        " - elamigos",
        "™",
        "®",
    ];
    loop {
        let low = s.to_lowercase();
        let mut changed = false;
        for pat in strip_patterns {
            if low.ends_with(pat) {
                s.truncate(s.len() - pat.len());
                s = s.trim_end_matches([' ', '-', '_', '.']).to_string();
                changed = true;
                break;
            }
        }
        if !changed {
            break;
        }
    }

    // Remove sufixo de versão solta no fim ("v.0.0.7", "v1.5.5", "2023-12-10")
    let words: Vec<&str> = s.split_whitespace().collect();
    let mut kept = words.len();
    while kept > 1 {
        let last = words[kept - 1];
        let low = last.to_lowercase();
        let is_ver = (low.starts_with('v')
            && low.len() >= 3
            && low[1..].chars().all(|c| c.is_ascii_digit() || c == '.'))
            || (last.len() == 10
                && last.as_bytes()[4] == b'-'
                && last.as_bytes()[7] == b'-'
                && last.chars().all(|c| c.is_ascii_digit() || c == '-'))
            || matches!(low.as_str(), "ptbr" | "pt-br" | "br" | "4k" | "hd+" | "repack");
        if is_ver {
            kept -= 1;
        } else {
            break;
        }
    }
    s = words[..kept].join(" ");
    s = s.trim_matches([' ', '-', '_', '.']).to_string();

    // Converte ALL CAPS ("DOWNHILL DOMINATION") para Title Case legível (preservando siglas curtas como HD, II, III, IV)
    let letters: Vec<char> = s.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() >= 5 && letters.iter().all(|c| c.is_uppercase()) {
        s = s
            .split_whitespace()
            .map(|w| {
                if matches!(w, "II" | "III" | "IV" | "VI" | "VII" | "VIII" | "HD" | "GT" | "FIFA" | "NBA" | "WWE" | "UFC" | "SF3") {
                    w.to_string()
                } else {
                    let mut chars = w.chars();
                    match chars.next() {
                        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str().to_lowercase()),
                        None => String::new(),
                    }
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
    }

    // Colapsa espaços duplicados
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Faz parse do arquivo binário Sony `PARAM.SFO` (PS3 RPCS3 e PS4 shadPS4 — formato `\0PSF`).
pub fn parse_param_sfo(data: &[u8]) -> Option<HashMap<String, String>> {
    if data.len() < 20 || &data[0..4] != b"\x00PSF" {
        return None;
    }
    let key_table_off = u32::from_le_bytes(data[8..12].try_into().ok()?) as usize;
    let data_table_off = u32::from_le_bytes(data[12..16].try_into().ok()?) as usize;
    let entry_count = u32::from_le_bytes(data[16..20].try_into().ok()?) as usize;
    if entry_count == 0 || entry_count > 512 || key_table_off >= data.len() || data_table_off > data.len() {
        return None;
    }
    let mut out = HashMap::new();
    for i in 0..entry_count {
        let base = 20 + i * 16;
        if base + 16 > data.len() {
            break;
        }
        let k_off = u16::from_le_bytes(data[base..base + 2].try_into().ok()?) as usize;
        let fmt = u16::from_le_bytes(data[base + 2..base + 4].try_into().ok()?);
        let d_len = u32::from_le_bytes(data[base + 4..base + 8].try_into().ok()?) as usize;
        let v_off = u32::from_le_bytes(data[base + 12..base + 16].try_into().ok()?) as usize;

        let ks = key_table_off + k_off;
        if ks >= data.len() {
            continue;
        }
        let Some(rel_end) = data[ks..].iter().position(|&b| b == 0) else {
            continue;
        };
        let key = String::from_utf8_lossy(&data[ks..ks + rel_end]).to_string();
        // 0x0204 = UTF-8 null-terminated string, 0x0004 = UTF-8 raw string
        if fmt == 0x0204 || fmt == 0x0004 {
            let vs = data_table_off + v_off;
            let ve = (vs + d_len).min(data.len());
            if vs < ve {
                let raw = &data[vs..ve];
                let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
                let val = String::from_utf8_lossy(&raw[..end]).trim().to_string();
                out.insert(key, val);
            }
        }
    }
    Some(out)
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Classifica um arquivo `.iso` inspecionando PVD ISO-9660 (`0x8000`) + Path Table + Root Directory.
pub fn classify_iso_bytes(head: &[u8], extra_meta: &[u8], file_name: &str) -> DiscPlatform {
    let fname_low = file_name.to_lowercase();
    // 1. Nintendo GameCube / Wii magic words (offset 0x18 = Wii 0x5D1C9EA3, offset 0x1C = GC 0xC2339F3D)
    if head.len() >= 0x20 {
        if &head[0x18..0x1C] == [0x5D, 0x1C, 0x9E, 0xA3] || &head[0x1C..0x20] == [0xC2, 0x33, 0x9F, 0x3D] {
            return DiscPlatform::GcWii;
        }
    }

    // 2. ISO-9660 Primary Volume Descriptor (offset 0x8000, magic "CD001")
    let mut sys_id = String::new();
    let mut vol_id = String::new();
    if head.len() >= 0x8050 && &head[0x8001..0x8006] == b"CD001" {
        sys_id = String::from_utf8_lossy(&head[0x8008..0x8028])
            .trim_matches(|c: char| c.is_whitespace() || c == '\0')
            .to_uppercase();
        vol_id = String::from_utf8_lossy(&head[0x8028..0x8048])
            .trim_matches(|c: char| c.is_whitespace() || c == '\0')
            .to_uppercase();
    }

    let extra_up: Vec<u8> = extra_meta.iter().map(|b| b.to_ascii_uppercase()).collect();
    let has_meta = |pat: &[u8]| contains_bytes(&extra_up, pat) || contains_bytes(head, pat);

    // PS3 (verificar antes de PS4 porque ambos têm EBOOT.BIN)
    if vol_id == "PS3VOLUME"
        || has_meta(b"PS3_DISC.SFB")
        || has_meta(b"PS3_GAME")
        || fname_low.contains("[bcus")
        || fname_low.contains("[blus")
        || fname_low.contains("[bces")
        || fname_low.contains("[bles")
        || fname_low.contains("[npub")
        || fname_low.contains("[npeb")
    {
        return DiscPlatform::Ps3;
    }

    // PSP
    if sys_id == "PSP GAME" || has_meta(b"PSP_GAME") || has_meta(b"UMD_DATA.BIN") {
        return DiscPlatform::Psp;
    }

    // PS2
    if sys_id == "PLAYSTATION"
        || has_meta(b"BOOT2 = CDROM0:")
        || has_meta(b"BOOT2=CDROM0:")
        || has_meta(b"SYSTEM.CNF")
        || has_meta(b"SLUS_")
        || has_meta(b"SLES_")
        || has_meta(b"SCUS_")
        || has_meta(b"SCES_")
        || has_meta(b"SLPM_")
    {
        return DiscPlatform::Ps2;
    }

    // PS4 (shadPS4 / dump PS4 em ISO: contém SCE_SYS, CUSA ou EBOOT.BIN sem ser PS3/PSP)
    if has_meta(b"SCE_SYS")
        || has_meta(b"EBOOT.BIN")
        || has_meta(b"CUSA")
        || has_meta(b"SHADPS4")
    {
        return DiscPlatform::Ps4;
    }

    // PC Installer ISO (scene/GOG/disc setup — nunca listar como jogo emulado!)
    if sys_id.starts_with("WIN")
        || has_meta(b"SETUP.EXE")
        || has_meta(b"AUTORUN.INF")
        || fname_low.starts_with("rune-")
        || fname_low.starts_with("codex-")
        || fname_low.starts_with("flt-")
        || fname_low.starts_with("tenoke-")
        || fname_low.starts_with("voices38-")
    {
        return DiscPlatform::PcSetup;
    }

    DiscPlatform::Unknown
}

fn classify_iso_file(path: &Path) -> DiscPlatform {
    let Ok(mut f) = File::open(path) else {
        return DiscPlatform::Unknown;
    };
    let fname = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    // Lê os primeiros 36 KB (magic GC/Wii + ISO-9660 PVD em 0x8000..0x8800)
    let mut head = vec![0u8; 36 * 1024];
    let n = f.read(&mut head).unwrap_or(0);
    head.truncate(n);

    // Se o PVD já define PS2/PS3/PSP/GC diretamente, termina em < 0.05 ms sem seek extra
    let quick = classify_iso_bytes(&head, &[], &fname);
    if matches!(
        quick,
        DiscPlatform::Ps2 | DiscPlatform::Ps3 | DiscPlatform::Psp | DiscPlatform::GcWii
    ) {
        return quick;
    }

    // Caso contrário (ex.: PS4 ISO com sys_id="WINDOWS" como Bloodborne.iso), lê a Path Table e o Root Dir (< 48 KB!)
    let mut extra = Vec::new();
    if head.len() >= 0x80B0 && &head[0x8001..0x8006] == b"CD001" {
        let pvd = &head[0x8000..0x80B0];
        let pt_size = u32::from_le_bytes(pvd[132..136].try_into().unwrap_or([0; 4])) as usize;
        let pt_lba = u32::from_le_bytes(pvd[140..144].try_into().unwrap_or([0; 4])) as u64;
        let root_lba = u32::from_le_bytes(pvd[158..162].try_into().unwrap_or([0; 4])) as u64;
        let root_len = u32::from_le_bytes(pvd[166..170].try_into().unwrap_or([0; 4])) as usize;

        if pt_lba > 0 && pt_size > 0 {
            let take = pt_size.min(32 * 1024);
            if f.seek(SeekFrom::Start(pt_lba * 2048)).is_ok() {
                let mut pt = vec![0u8; take];
                if let Ok(rn) = f.read(&mut pt) {
                    extra.extend_from_slice(&pt[..rn]);
                }
            }
        }
        if root_lba > 0 && root_len > 0 {
            let take = root_len.min(16 * 1024);
            if f.seek(SeekFrom::Start(root_lba * 2048)).is_ok() {
                let mut rd = vec![0u8; take];
                if let Ok(rn) = f.read(&mut rd) {
                    extra.extend_from_slice(&rd[..rn]);
                }
            }
        }
    }
    classify_iso_bytes(&head, &extra, &fname)
}

fn make_stable_id(prefix: &str, key: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in key.to_lowercase().as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{prefix}:{h:016x}")
}

fn parse_pcsx2_ini(ini: &Path, dirs: &mut Vec<PathBuf>) {
    let Ok(text) = fs::read_to_string(ini) else {
        return;
    };
    let mut in_gamelist = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_gamelist = t.eq_ignore_ascii_case("[GameList]");
            continue;
        }
        if !in_gamelist {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let kl = k.trim();
            if kl.eq_ignore_ascii_case("RecursivePaths") || kl.eq_ignore_ascii_case("Paths") {
                let p = PathBuf::from(v.trim().trim_matches('"'));
                if p.is_dir() {
                    dirs.push(p);
                }
            }
        }
    }
}

fn parse_cemu_settings(xml_path: &Path, dirs: &mut Vec<PathBuf>) {
    let Ok(text) = fs::read_to_string(xml_path) else {
        return;
    };
    let Some(start) = text.find("<GamePaths>") else {
        return;
    };
    let Some(rel_end) = text[start..].find("</GamePaths>") else {
        return;
    };
    let block = &text[start..start + rel_end];
    let mut cur = block;
    while let Some(a) = cur.find("<Entry>") {
        let after = &cur[a + 7..];
        let Some(b) = after.find("</Entry>") else { break };
        let p = PathBuf::from(after[..b].trim().replace('/', "\\"));
        if p.is_dir() {
            dirs.push(p);
        }
        cur = &after[b + 8..];
    }
}

fn parse_yuzu_like_ini(ini: &Path, dirs: &mut Vec<PathBuf>) {
    let Ok(text) = fs::read_to_string(ini) else {
        return;
    };
    for line in text.lines() {
        let t = line.trim();
        let low = t.to_lowercase();
        if low.starts_with("paths\\gamedirs\\") && low.contains("\\path=") {
            if let Some((_, val)) = t.split_once('=') {
                let v = val.trim().trim_matches('"').replace('/', "\\");
                if v.len() >= 3 && !v.eq_ignore_ascii_case("SDMC") && !v.eq_ignore_ascii_case("UserNAND") && !v.eq_ignore_ascii_case("SysNAND") {
                    let p = PathBuf::from(v);
                    if p.is_dir() {
                        dirs.push(p);
                    }
                }
            }
        }
    }
}

fn parse_shadps4_config(path: &Path, dirs: &mut Vec<PathBuf>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    // Suporta tanto `game_install_dirs = ["D:/PS4", ...]` (TOML) quanto `install_dir=...` (INI)
    for line in text.lines() {
        let t = line.trim();
        let low = t.to_lowercase();
        if low.contains("game_install_dir") || low.contains("install_dir") {
            let mut rest = t;
            while let Some(q1) = rest.find('"') {
                let after = &rest[q1 + 1..];
                let Some(q2) = after.find('"') else { break };
                let candidate = after[..q2].replace("\\\\", "\\").replace('/', "\\");
                let p = PathBuf::from(&candidate);
                if p.is_dir() {
                    dirs.push(p);
                }
                rest = &after[q2 + 1..];
            }
        }
    }
}

/// Descobre emuladores instalados (AppData/Documents) e portáteis nas raízes de varredura.
fn discover_emulators(roots: &[PathBuf]) -> FoundEmulators {
    let mut found = FoundEmulators::default();

    // 1. Configs padrão em %APPDATA% / %LOCALAPPDATA% / Documents
    if let Ok(roaming) = std::env::var("APPDATA") {
        let r = PathBuf::from(&roaming);
        parse_pcsx2_ini(&r.join(r"PCSX2\inis\PCSX2.ini"), &mut found.pcsx2_dirs);
        parse_cemu_settings(&r.join(r"Cemu\settings.xml"), &mut found.cemu_dirs);
        for sw in ["eden", "yuzu", "citron", "sudachi"] {
            parse_yuzu_like_ini(&r.join(sw).join(r"config\qt-config.ini"), &mut found.switch_dirs);
        }
        parse_shadps4_config(&r.join(r"shadPS4\config.toml"), &mut found.shadps4_dirs);
        parse_shadps4_config(&r.join(r"shadPS4\qt_config.ini"), &mut found.shadps4_dirs);
        if r.join(r"rpcs3\dev_hdd0\game").is_dir() {
            found.rpcs3_roots.push(r.join("rpcs3"));
        }
        if let Ok(text) = fs::read_to_string(r.join(r"Ryujinx\Config.json")) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(arr) = v["game_dirs"].as_array() {
                    for d in arr.iter().filter_map(|x| x.as_str()) {
                        let p = PathBuf::from(d);
                        if p.is_dir() {
                            found.switch_dirs.push(p);
                        }
                    }
                }
            }
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let docs = PathBuf::from(profile).join("Documents");
        parse_pcsx2_ini(&docs.join(r"PCSX2\inis\PCSX2.ini"), &mut found.pcsx2_dirs);
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let l = PathBuf::from(&local);
        parse_shadps4_config(&l.join(r"shadPS4\config.toml"), &mut found.shadps4_dirs);
        // Executáveis comuns em %LOCALAPPDATA%\Programs ou subpastas
        for (exe_rel, kind) in [
            (r"Programs\PCSX2\pcsx2-qt.exe", "pcsx2"),
            (r"Programs\RPCS3\rpcs3.exe", "rpcs3"),
            (r"Programs\shadPS4\shadPS4.exe", "shadps4"),
            (r"Programs\Cemu\Cemu.exe", "cemu"),
            (r"Programs\Eden\eden.exe", "eden"),
            (r"Programs\Ryujinx\Ryujinx.exe", "ryujinx"),
        ] {
            let p = l.join(exe_rel);
            if p.is_file() {
                register_emulator_exe(&mut found, &p, kind);
            }
        }
    }

    // 2. Varredura rápida (até profundidade 3) nas raízes de jogos/emuladores para achar emuladores portáteis
    for root in roots {
        scan_for_emulators_in_dir(root, 0, 3, &mut found);
    }

    // Deduplica listas de diretórios
    dedup_paths(&mut found.pcsx2_dirs);
    dedup_paths(&mut found.rpcs3_roots);
    dedup_paths(&mut found.shadps4_dirs);
    dedup_paths(&mut found.cemu_dirs);
    dedup_paths(&mut found.switch_dirs);
    found
}

fn dedup_paths(list: &mut Vec<PathBuf>) {
    let mut seen = HashSet::new();
    list.retain(|p| {
        let k = p.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string();
        seen.insert(k)
    });
}

fn register_emulator_exe(found: &mut FoundEmulators, exe: &Path, kind: &str) {
    let dir = exe.parent().unwrap_or(exe);
    match kind {
        "pcsx2" => {
            if found.pcsx2.is_none() {
                found.pcsx2 = Some(exe.to_path_buf());
            }
            parse_pcsx2_ini(&dir.join(r"inis\PCSX2.ini"), &mut found.pcsx2_dirs);
            for sub in ["jogo", "jogos", "games", "roms", "isos"] {
                let s = dir.join(sub);
                if s.is_dir() {
                    found.pcsx2_dirs.push(s);
                }
            }
            if let Some(parent) = dir.parent() {
                // Evita adicionar a raiz inteira de um disco (`C:\` ou `D:\`)
                if parent.components().count() >= 3 {
                    found.pcsx2_dirs.push(parent.to_path_buf());
                }
            }
        }
        "rpcs3" => {
            if found.rpcs3.is_none() {
                found.rpcs3 = Some(exe.to_path_buf());
            }
            if dir.join(r"dev_hdd0\game").is_dir() {
                found.rpcs3_roots.push(dir.to_path_buf());
            }
        }
        "shadps4" => {
            if found.shadps4.is_none() {
                found.shadps4 = Some(exe.to_path_buf());
            }
            parse_shadps4_config(&dir.join(r"user\config.toml"), &mut found.shadps4_dirs);
            parse_shadps4_config(&dir.join("config.toml"), &mut found.shadps4_dirs);
            for sub in ["games", "jogos"] {
                let s = dir.join(sub);
                if s.is_dir() {
                    found.shadps4_dirs.push(s);
                }
            }
        }
        "cemu" => {
            if found.cemu.is_none() {
                found.cemu = Some(exe.to_path_buf());
            }
            parse_cemu_settings(&dir.join("settings.xml"), &mut found.cemu_dirs);
        }
        "eden" | "yuzu" | "citron" | "sudachi" | "ryujinx" => {
            if found.switch_emu.is_none() {
                let label = match kind {
                    "eden" => "Eden",
                    "yuzu" => "Yuzu",
                    "citron" => "Citron",
                    "sudachi" => "Sudachi",
                    _ => "Ryujinx",
                };
                found.switch_emu = Some((label.into(), exe.to_path_buf()));
            }
            parse_yuzu_like_ini(&dir.join(r"user\config\qt-config.ini"), &mut found.switch_dirs);
        }
        "dolphin" => {
            if found.dolphin.is_none() {
                found.dolphin = Some(exe.to_path_buf());
            }
        }
        "ppsspp" => {
            if found.ppsspp.is_none() {
                found.ppsspp = Some(exe.to_path_buf());
            }
        }
        "duckstation" => {
            if found.duckstation.is_none() {
                found.duckstation = Some(exe.to_path_buf());
            }
        }
        "xenia" => {
            if found.xenia.is_none() {
                found.xenia = Some(exe.to_path_buf());
            }
        }
        _ => {}
    }
}

fn match_emulator_exe_name(fname_low: &str) -> Option<&'static str> {
    match fname_low {
        "pcsx2-qt.exe" | "pcsx2.exe" => Some("pcsx2"),
        "rpcs3.exe" => Some("rpcs3"),
        "shadps4.exe" => Some("shadps4"),
        "cemu.exe" => Some("cemu"),
        "eden.exe" => Some("eden"),
        "yuzu.exe" => Some("yuzu"),
        "citron.exe" => Some("citron"),
        "sudachi.exe" => Some("sudachi"),
        "ryujinx.exe" => Some("ryujinx"),
        "dolphin.exe" => Some("dolphin"),
        "ppssppwindows64.exe" | "ppssppwindows.exe" => Some("ppsspp"),
        "duckstation-qt-x64-releaseltcg.exe" | "duckstation.exe" => Some("duckstation"),
        "xenia.exe" | "xenia_canary.exe" => Some("xenia"),
        _ => None,
    }
}

fn scan_for_emulators_in_dir(dir: &Path, depth: usize, max_depth: usize, found: &mut FoundEmulators) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let low = name.to_lowercase();
        if p.is_file() {
            if let Some(kind) = match_emulator_exe_name(&low) {
                register_emulator_exe(found, &p, kind);
            }
        } else if p.is_dir() && depth < max_depth && !should_skip_dir(&low) {
            subdirs.push(p);
        }
    }
    for sub in subdirs {
        scan_for_emulators_in_dir(&sub, depth + 1, max_depth, found);
    }
}

/// Detecta jogos PS3 instalados dentro de `dev_hdd0/game/*/PARAM.SFO` (RPCS3).
fn collect_rpcs3_games(found: &FoundEmulators, out: &mut Vec<Game>) {
    for root in &found.rpcs3_roots {
        let game_dir = root.join(r"dev_hdd0\game");
        let Ok(entries) = fs::read_dir(&game_dir) else {
            continue;
        };
        let exe = found.rpcs3.clone().or_else(|| {
            let cand = root.join("rpcs3.exe");
            cand.is_file().then_some(cand)
        });
        for entry in entries.flatten() {
            let gdir = entry.path();
            if !gdir.is_dir() {
                continue;
            }
            let dir_name = entry.file_name().to_string_lossy().to_string();
            if dir_name.starts_with('.') || dir_name.eq_ignore_ascii_case("TEST12345") {
                continue;
            }
            let eboot = gdir.join(r"USRDIR\EBOOT.BIN");
            let sfo = gdir.join("PARAM.SFO");
            if !eboot.is_file() || !sfo.is_file() {
                continue;
            }
            let Ok(bytes) = fs::read(&sfo) else { continue };
            let Some(kv) = parse_param_sfo(&bytes) else { continue };
            // Ignora patches/dados que não sejam jogo (HG = Harddrive Game, DG = Disc Game)
            let cat = kv.get("CATEGORY").map(|s| s.as_str()).unwrap_or("");
            if !cat.is_empty() && cat != "HG" && cat != "DG" && cat != "2P" {
                continue;
            }
            let raw_title = kv.get("TITLE").cloned().unwrap_or_else(|| dir_name.clone());
            let title = clean_game_title(&raw_title);
            if title.is_empty() {
                continue;
            }
            let title_id = kv.get("TITLE_ID").cloned().unwrap_or(dir_name);
            let launch_args = if exe.is_some() {
                vec!["--no-gui".into(), eboot.to_string_lossy().to_string()]
            } else {
                Vec::new()
            };
            out.push(Game {
                id: format!("rpcs3:{}", title_id.to_lowercase()),
                name: title,
                launcher: "PS3 (RPCS3)".into(),
                install_dir: gdir.to_string_lossy().to_string(),
                installed: true,
                cover_url: None,
                hero_url: None,
                square_url: None,
                exe_path: exe.as_ref().map(|p| p.to_string_lossy().to_string()),
                launch_args,
                custom: false,
                genres: Vec::new(),
                developer: None,
                release_year: None,
                playtime_mins: 0,
            });
        }
    }
}

/// Detecta jogos PS4 extraídos em pastas do shadPS4 (`eboot.bin` + `sce_sys/param.sfo`).
fn collect_shadps4_games(found: &FoundEmulators, out: &mut Vec<Game>) {
    for root in &found.shadps4_dirs {
        let Ok(entries) = fs::read_dir(root) else { continue };
        for entry in entries.flatten() {
            let gdir = entry.path();
            if !gdir.is_dir() {
                continue;
            }
            let eboot = gdir.join("eboot.bin");
            let sfo = gdir.join(r"sce_sys\param.sfo");
            if !eboot.is_file() || !sfo.is_file() {
                continue;
            }
            let Ok(bytes) = fs::read(&sfo) else { continue };
            let Some(kv) = parse_param_sfo(&bytes) else { continue };
            let raw_title = kv
                .get("TITLE")
                .cloned()
                .unwrap_or_else(|| entry.file_name().to_string_lossy().to_string());
            let title = clean_game_title(&raw_title);
            if title.is_empty() {
                continue;
            }
            let title_id = kv
                .get("TITLE_ID")
                .cloned()
                .unwrap_or_else(|| entry.file_name().to_string_lossy().to_string());
            let launch_args = if found.shadps4.is_some() {
                vec![eboot.to_string_lossy().to_string()]
            } else {
                Vec::new()
            };
            out.push(Game {
                id: format!("ps4:{}", title_id.to_lowercase()),
                name: title,
                launcher: "PS4 (shadPS4)".into(),
                install_dir: gdir.to_string_lossy().to_string(),
                installed: true,
                cover_url: None,
                hero_url: None,
                square_url: None,
                exe_path: found.shadps4.as_ref().map(|p| p.to_string_lossy().to_string()),
                launch_args,
                custom: false,
                genres: Vec::new(),
                developer: None,
                release_year: None,
                playtime_mins: 0,
            });
        }
    }
}

/// Detecta jogos Wii U nas pastas do Cemu (`.wua`, `.wux`, `.wud` ou subpasta com `code/*.rpx`).
fn collect_cemu_games(found: &FoundEmulators, out: &mut Vec<Game>) {
    for root in &found.cemu_dirs {
        let Ok(entries) = fs::read_dir(root) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let low = name.to_lowercase();
            if low.contains("dlc") || low.contains("update") || low.contains("patch") {
                if !low.contains("game") && !low.contains("+") {
                    continue;
                }
            }
            let target_file: Option<PathBuf> = if p.is_file() {
                matches!(
                    p.extension().and_then(|e| e.to_str()).map(|s| s.to_lowercase()).as_deref(),
                    Some("wua" | "wux" | "wud" | "rpx")
                )
                .then_some(p.clone())
            } else if p.is_dir() {
                find_cemu_rpx(&p)
            } else {
                None
            };
            let Some(rom) = target_file else { continue };
            let title = clean_game_title(&name);
            if title.is_empty() {
                continue;
            }
            let launch_args = if found.cemu.is_some() {
                vec!["-f".into(), "-g".into(), rom.to_string_lossy().to_string()]
            } else {
                Vec::new()
            };
            out.push(Game {
                id: make_stable_id("cemu", &rom.to_string_lossy()),
                name: title,
                launcher: "Wii U (Cemu)".into(),
                install_dir: p.parent().unwrap_or(root).to_string_lossy().to_string(),
                installed: true,
                cover_url: None,
                hero_url: None,
                square_url: None,
                exe_path: found.cemu.as_ref().map(|e| e.to_string_lossy().to_string()),
                launch_args,
                custom: false,
                genres: Vec::new(),
                developer: None,
                release_year: None,
                playtime_mins: 0,
            });
        }
    }
}

fn find_cemu_rpx(dir: &Path) -> Option<PathBuf> {
    let code_dir = dir.join("code");
    if let Ok(entries) = fs::read_dir(&code_dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_file()
                && p.extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("rpx"))
            {
                return Some(p);
            }
        }
    }
    // 1 nível extra (ex.: `GAME + UPDATE + DLC/The Legend of Zelda.../code/*.rpx`)
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let sub = e.path();
            if sub.is_dir() {
                let low = e.file_name().to_string_lossy().to_lowercase();
                if low.contains("dlc") || low.contains("update") {
                    continue;
                }
                let code2 = sub.join("code");
                if let Ok(c_entries) = fs::read_dir(&code2) {
                    for ce in c_entries.flatten() {
                        let p = ce.path();
                        if p.is_file()
                            && p.extension()
                                .and_then(|x| x.to_str())
                                .is_some_and(|s| s.eq_ignore_ascii_case("rpx"))
                        {
                            return Some(p);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Detecta ROMs/ISOs (PS2, PS3, PS4, Switch, GC/Wii, PSP, Xbox 360) em pastas de emuladores e pastas locais de jogos.
fn scan_roms_in_dir(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    hint_ps2: bool,
    found: &FoundEmulators,
    seen_files: &mut HashSet<String>,
    out: &mut Vec<Game>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let low = name.to_lowercase();

        if p.is_dir() {
            // Se esta pasta for um jogo PS4 extraído (`eboot.bin` + `sce_sys/param.sfo`), coleta diretamente!
            if p.join("eboot.bin").is_file() && p.join(r"sce_sys\param.sfo").is_file() {
                let key = p.to_string_lossy().to_lowercase();
                if seen_files.insert(key) {
                    if let Ok(bytes) = fs::read(p.join(r"sce_sys\param.sfo")) {
                        if let Some(kv) = parse_param_sfo(&bytes) {
                            let raw_title = kv.get("TITLE").cloned().unwrap_or_else(|| name.clone());
                            let title = clean_game_title(&raw_title);
                            if !title.is_empty() {
                                let title_id = kv.get("TITLE_ID").cloned().unwrap_or_else(|| name.clone());
                                let eboot = p.join("eboot.bin");
                                let launch_args = if found.shadps4.is_some() {
                                    vec![eboot.to_string_lossy().to_string()]
                                } else {
                                    Vec::new()
                                };
                                out.push(Game {
                                    id: format!("ps4:{}", title_id.to_lowercase()),
                                    name: title,
                                    launcher: "PS4 (shadPS4)".into(),
                                    install_dir: p.to_string_lossy().to_string(),
                                    installed: true,
                                    cover_url: None,
                                    hero_url: None,
                square_url: None,
                                    exe_path: found.shadps4.as_ref().map(|e| e.to_string_lossy().to_string()),
                                    launch_args,
                                    custom: false,
                                    genres: Vec::new(),
                                    developer: None,
                                    release_year: None,
                                    playtime_mins: 0,
                                });
                            }
                        }
                    }
                }
                continue;
            }
            if depth < max_depth && !should_skip_dir(&low) {
                let child_ps2 = hint_ps2 || low.contains("pcsx2") || low == "jogo" || low == "ps2";
                subdirs.push((p, child_ps2));
            }
            continue;
        }

        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_lowercase())
            .unwrap_or_default();
        if !matches!(
            ext.as_str(),
            "iso" | "chd" | "cso" | "nsp" | "xci" | "rvz" | "gcz" | "wbfs" | "pbp" | "xex"
        ) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        // ROMs/ISOs de console relevantes têm >= 15 MB (evita arquivos auxiliares/patches minúsculos)
        if meta.len() < 15 * 1024 * 1024 {
            continue;
        }
        // Ignora updates e DLCs explícitos de Switch/PS
        if matches!(ext.as_str(), "nsp" | "xci") && (low.contains("update") || low.contains("dlc") || low.contains("[upd]")) {
            continue;
        }

        let canonical = p.to_string_lossy().to_lowercase();
        if !seen_files.insert(canonical.clone()) {
            continue;
        }

        let title = clean_game_title(&name);
        if title.is_empty() {
            continue;
        }
        let parent_dir = p.parent().unwrap_or(dir).to_string_lossy().to_string();

        match ext.as_str() {
            "iso" => {
                let platform = classify_iso_file(&p);
                let resolved = if platform == DiscPlatform::Unknown && hint_ps2 {
                    DiscPlatform::Ps2
                } else {
                    platform
                };
                match resolved {
                    DiscPlatform::Ps2 => {
                        let (exe_path, launch_args) = if let Some(pcsx2) = &found.pcsx2 {
                            (
                                Some(pcsx2.to_string_lossy().to_string()),
                                vec!["-fullscreen".into(), "--".into(), p.to_string_lossy().to_string()],
                            )
                        } else {
                            (None, Vec::new())
                        };
                        out.push(Game {
                            id: make_stable_id("ps2", &canonical),
                            name: title,
                            launcher: "PS2 (PCSX2)".into(),
                            install_dir: parent_dir,
                            installed: true,
                            cover_url: None,
                            hero_url: None,
                square_url: None,
                            exe_path,
                            launch_args,
                            custom: false,
                            genres: Vec::new(),
                            developer: None,
                            release_year: None,
                            playtime_mins: 0,
                        });
                    }
                    DiscPlatform::Ps3 => {
                        let (exe_path, launch_args) = if let Some(rpcs3) = &found.rpcs3 {
                            (
                                Some(rpcs3.to_string_lossy().to_string()),
                                vec!["--no-gui".into(), p.to_string_lossy().to_string()],
                            )
                        } else {
                            (None, Vec::new())
                        };
                        out.push(Game {
                            id: make_stable_id("ps3iso", &canonical),
                            name: title,
                            launcher: "PS3 (RPCS3)".into(),
                            install_dir: parent_dir,
                            installed: true,
                            cover_url: None,
                            hero_url: None,
                square_url: None,
                            exe_path,
                            launch_args,
                            custom: false,
                            genres: Vec::new(),
                            developer: None,
                            release_year: None,
                            playtime_mins: 0,
                        });
                    }
                    DiscPlatform::Ps4 => {
                        let (exe_path, launch_args) = if let Some(s4) = &found.shadps4 {
                            (
                                Some(s4.to_string_lossy().to_string()),
                                vec![p.to_string_lossy().to_string()],
                            )
                        } else {
                            (None, Vec::new())
                        };
                        out.push(Game {
                            id: make_stable_id("ps4iso", &canonical),
                            name: title,
                            launcher: "PS4 (shadPS4)".into(),
                            install_dir: parent_dir,
                            installed: true,
                            cover_url: None,
                            hero_url: None,
                square_url: None,
                            exe_path,
                            launch_args,
                            custom: false,
                            genres: Vec::new(),
                            developer: None,
                            release_year: None,
                            playtime_mins: 0,
                        });
                    }
                    DiscPlatform::Psp => {
                        let (exe_path, launch_args) = if let Some(emu) = &found.ppsspp {
                            (Some(emu.to_string_lossy().to_string()), vec![p.to_string_lossy().to_string()])
                        } else {
                            (None, Vec::new())
                        };
                        out.push(Game {
                            id: make_stable_id("psp", &canonical),
                            name: title,
                            launcher: "PSP (PPSSPP)".into(),
                            install_dir: parent_dir,
                            installed: true,
                            cover_url: None,
                            hero_url: None,
                square_url: None,
                            exe_path,
                            launch_args,
                            custom: false,
                            genres: Vec::new(),
                            developer: None,
                            release_year: None,
                            playtime_mins: 0,
                        });
                    }
                    DiscPlatform::GcWii => {
                        let (exe_path, launch_args) = if let Some(emu) = &found.dolphin {
                            (
                                Some(emu.to_string_lossy().to_string()),
                                vec!["-b".into(), "-e".into(), p.to_string_lossy().to_string()],
                            )
                        } else {
                            (None, Vec::new())
                        };
                        out.push(Game {
                            id: make_stable_id("dolphin", &canonical),
                            name: title,
                            launcher: "GC/Wii (Dolphin)".into(),
                            install_dir: parent_dir,
                            installed: true,
                            cover_url: None,
                            hero_url: None,
                square_url: None,
                            exe_path,
                            launch_args,
                            custom: false,
                            genres: Vec::new(),
                            developer: None,
                            release_year: None,
                            playtime_mins: 0,
                        });
                    }
                    DiscPlatform::PcSetup | DiscPlatform::Unknown => {}
                }
            }
            "chd" | "cso" => {
                // CHD/CSO: PS2 quando há PCSX2 ou dica PS2, caso contrário PSP/PS1
                let (launcher, exe_path, launch_args) = if hint_ps2 || found.pcsx2.is_some() {
                    let args = found
                        .pcsx2
                        .as_ref()
                        .map(|_| vec!["-fullscreen".into(), "--".into(), p.to_string_lossy().to_string()])
                        .unwrap_or_default();
                    ("PS2 (PCSX2)", found.pcsx2.as_ref().map(|e| e.to_string_lossy().to_string()), args)
                } else if found.duckstation.is_some() {
                    let args = vec!["-fullscreen".into(), "--".into(), p.to_string_lossy().to_string()];
                    ("PS1 (DuckStation)", found.duckstation.as_ref().map(|e| e.to_string_lossy().to_string()), args)
                } else {
                    ("PS2 (PCSX2)", None, Vec::new())
                };
                out.push(Game {
                    id: make_stable_id("chd", &canonical),
                    name: title,
                    launcher: launcher.into(),
                    install_dir: parent_dir,
                    installed: true,
                    cover_url: None,
                    hero_url: None,
                square_url: None,
                    exe_path,
                    launch_args,
                    custom: false,
                    genres: Vec::new(),
                    developer: None,
                    release_year: None,
                    playtime_mins: 0,
                });
            }
            "nsp" | "xci" => {
                let (label, exe_path, launch_args) = if let Some((ename, epath)) = &found.switch_emu {
                    let args = if ename == "Ryujinx" {
                        vec![p.to_string_lossy().to_string()]
                    } else {
                        vec!["-f".into(), "-g".into(), p.to_string_lossy().to_string()]
                    };
                    (
                        format!("Switch ({ename})"),
                        Some(epath.to_string_lossy().to_string()),
                        args,
                    )
                } else {
                    ("Switch (Emulador)".into(), None, Vec::new())
                };
                out.push(Game {
                    id: make_stable_id("switch", &canonical),
                    name: title,
                    launcher: label,
                    install_dir: parent_dir,
                    installed: true,
                    cover_url: None,
                    hero_url: None,
                square_url: None,
                    exe_path,
                    launch_args,
                    custom: false,
                    genres: Vec::new(),
                    developer: None,
                    release_year: None,
                    playtime_mins: 0,
                });
            }
            "rvz" | "gcz" | "wbfs" => {
                let (exe_path, launch_args) = if let Some(emu) = &found.dolphin {
                    (
                        Some(emu.to_string_lossy().to_string()),
                        vec!["-b".into(), "-e".into(), p.to_string_lossy().to_string()],
                    )
                } else {
                    (None, Vec::new())
                };
                out.push(Game {
                    id: make_stable_id("dolphin", &canonical),
                    name: title,
                    launcher: "GC/Wii (Dolphin)".into(),
                    install_dir: parent_dir,
                    installed: true,
                    cover_url: None,
                    hero_url: None,
                square_url: None,
                    exe_path,
                    launch_args,
                    custom: false,
                    genres: Vec::new(),
                    developer: None,
                    release_year: None,
                    playtime_mins: 0,
                });
            }
            "pbp" => {
                let (exe_path, launch_args) = if let Some(emu) = &found.ppsspp {
                    (Some(emu.to_string_lossy().to_string()), vec![p.to_string_lossy().to_string()])
                } else {
                    (None, Vec::new())
                };
                out.push(Game {
                    id: make_stable_id("psp", &canonical),
                    name: title,
                    launcher: "PSP (PPSSPP)".into(),
                    install_dir: parent_dir,
                    installed: true,
                    cover_url: None,
                    hero_url: None,
                square_url: None,
                    exe_path,
                    launch_args,
                    custom: false,
                    genres: Vec::new(),
                    developer: None,
                    release_year: None,
                    playtime_mins: 0,
                });
            }
            "xex" => {
                let (exe_path, launch_args) = if let Some(emu) = &found.xenia {
                    (Some(emu.to_string_lossy().to_string()), vec![p.to_string_lossy().to_string()])
                } else {
                    (None, Vec::new())
                };
                out.push(Game {
                    id: make_stable_id("xenia", &canonical),
                    name: title,
                    launcher: "Xbox 360 (Xenia)".into(),
                    install_dir: parent_dir,
                    installed: true,
                    cover_url: None,
                    hero_url: None,
                square_url: None,
                    exe_path,
                    launch_args,
                    custom: false,
                    genres: Vec::new(),
                    developer: None,
                    release_year: None,
                    playtime_mins: 0,
                });
            }
            _ => {}
        }
    }

    for (sub, child_ps2) in subdirs {
        scan_roms_in_dir(&sub, depth + 1, max_depth, child_ps2, found, seen_files, out);
    }
}

fn is_ignorable_portable_exe(fname_low: &str) -> bool {
    const BAD: &[&str] = &[
        "setup",
        "unins",
        "install",
        "redist",
        "vcredist",
        "vc_redist",
        "dxsetup",
        "crash",
        "report",
        "updater",
        "update",
        "config",
        "settings",
        "quicksfv",
        "verify",
        "loader",
        "keygen",
        "patch",
        "7z",
        "winrar",
        "retrobat",
        "playnite",
        "jogar - ",
    ];
    match_emulator_exe_name(fname_low).is_some()
        || BAD.iter().any(|b| fname_low.contains(b))
        || fname_low.ends_with("-setup.exe")
}

/// Encontra o executável principal de um jogo PC portátil/extraído (não repack/instalador) dentro de `dir`.
fn find_portable_pc_exe(dir: &Path, clean_title: &str) -> Option<PathBuf> {
    let title_key = norm_title_key(clean_title);
    let mut best: Option<(i64, u64, PathBuf)> = None;
    let check_dirs = [
        dir.to_path_buf(),
        dir.join("Game"),
        dir.join("Bin64"),
        dir.join("bin"),
        dir.join(r"Binaries\Win64"),
    ];
    for d in check_dirs {
        let Ok(entries) = fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let fname = e.file_name().to_string_lossy().to_lowercase();
            if !fname.ends_with(".exe") || is_ignorable_portable_exe(&fname) {
                continue;
            }
            let sz = e.metadata().map(|m| m.len()).unwrap_or(0);
            // Jogos reais têm exe >= 150 KB (ignora stubs minúsculos)
            if sz < 150 * 1024 {
                continue;
            }
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let stem_key = norm_title_key(&stem);
            let mut score: i64 = 0;
            if !title_key.is_empty() && stem_key == title_key {
                score += 500;
            } else if !title_key.is_empty() && (title_key.contains(&stem_key) || stem_key.contains(&title_key)) {
                score += 200;
            }
            if stem.is_ascii() {
                score += 40;
            }
            if best.as_ref().is_none_or(|b| (score, sz) > (b.0, b.1)) {
                best = Some((score, sz, p));
            }
        }
    }
    best.map(|(_, _, p)| p)
}

/// Detecta jogos PC portáteis/extraídos nas raízes de jogos (ex.: `C:\Games\ELDEN RING Tarnished Edition`, `D:\Torrents\Jogos\Adera`).
fn collect_portable_pc_games(roots: &[PathBuf], existing_dirs: &HashSet<String>, out: &mut Vec<Game>) {
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else { continue };
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let low = name.to_lowercase();
            if should_skip_dir(&low)
                || low.contains("repack")
                || low.contains("emulador")
                || low.contains("emulator")
                || low.contains("pcsx2")
                || low.contains("rpcs3")
                || low.contains("cemu")
                || low.contains("shadps4")
                || low.contains("crack")
                || low.contains("win_gog")
            {
                continue;
            }
            let dir_key = dir.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string();
            if existing_dirs.contains(&dir_key) {
                continue;
            }
            // Ignora pastas que são apenas instaladores (contêm setup*.exe sem exe de jogo) ou contêm emulador/ROMs já tratadas
            let mut has_emulator_child = false;
            if let Ok(subs) = fs::read_dir(&dir) {
                for se in subs.flatten() {
                    let slow = se.file_name().to_string_lossy().to_lowercase();
                    if match_emulator_exe_name(&slow).is_some()
                        || slow.contains("pcsx2")
                        || slow == "dev_hdd0"
                    {
                        has_emulator_child = true;
                        break;
                    }
                }
            }
            if has_emulator_child {
                continue;
            }
            let title = clean_game_title(&name);
            if title.len() < 2 {
                continue;
            }
            let Some(exe) = find_portable_pc_exe(&dir, &title) else {
                continue;
            };
            out.push(Game {
                id: make_stable_id("local", &dir_key),
                name: title,
                launcher: "Portátil".into(),
                install_dir: dir.to_string_lossy().to_string(),
                installed: true,
                cover_url: None,
                hero_url: None,
                square_url: None,
                exe_path: Some(exe.to_string_lossy().to_string()),
                launch_args: Vec::new(),
                custom: false,
                genres: Vec::new(),
                developer: None,
                release_year: None,
                playtime_mins: 0,
            });
        }
    }
}

/// Ponto de entrada principal: detecta jogos de emuladores (PS2, PS3, PS4, Wii U, Switch, GC/Wii, PSP, Xbox 360)
/// e jogos PC portáteis em pastas locais + pastas extras configuradas pelo usuário, sem duplicar jogos já existentes.
pub fn detect_all(cfg: &LibraryIntegrationsConfig, existing: &[Game]) -> Vec<Game> {
    if !cfg.emulators {
        return Vec::new();
    }
    let roots = scan_roots(cfg);
    let found = discover_emulators(&roots);

    let mut raw = Vec::new();
    collect_rpcs3_games(&found, &mut raw);
    collect_shadps4_games(&found, &mut raw);
    collect_cemu_games(&found, &mut raw);

    // Pastas onde procurar ROMs/ISOs: pastas dos emuladores + raízes padrão + pastas configuradas
    let mut seen_files = HashSet::new();
    for d in &found.pcsx2_dirs {
        scan_roms_in_dir(d, 0, 2, true, &found, &mut seen_files, &mut raw);
    }
    for d in &found.switch_dirs {
        scan_roms_in_dir(d, 0, 2, false, &found, &mut seen_files, &mut raw);
    }
    for d in &found.shadps4_dirs {
        scan_roms_in_dir(d, 0, 2, false, &found, &mut seen_files, &mut raw);
    }
    for r in &roots {
        scan_roms_in_dir(r, 0, 3, false, &found, &mut seen_files, &mut raw);
    }

    let existing_dirs: HashSet<String> = existing
        .iter()
        .filter(|g| !g.install_dir.is_empty())
        .map(|g| g.install_dir.to_lowercase().trim_end_matches('\\').to_string())
        .collect();
    collect_portable_pc_games(&roots, &existing_dirs, &mut raw);

    // Deduplica por ID e por título normalizado + plataforma (mantendo versão com executável pronto para abrir!)
    let existing_titles: HashSet<String> = existing
        .iter()
        .filter(|g| g.installed)
        .map(|g| norm_title_key(&g.name))
        .filter(|k| !k.is_empty())
        .collect();

    // Prioriza entradas que já têm exe_path resolvido (ex.: ISO ligada ao PCSX2 vencendo duplicata solta)
    raw.sort_by(|a, b| b.exe_path.is_some().cmp(&a.exe_path.is_some()));

    let mut seen_ids = HashSet::new();
    let mut seen_title_keys = HashSet::new();
    let mut out = Vec::new();
    for g in raw {
        if !seen_ids.insert(g.id.to_lowercase()) {
            continue;
        }
        let tk = norm_title_key(&g.name);
        if tk.is_empty() {
            continue;
        }
        // Se um jogo já existe instalado via loja/manual com o mesmo nome exato (ex.: Zelda on PC vs Cemu), evita duplicata
        if existing_titles.contains(&tk) {
            continue;
        }
        // Evita duplicar a mesma ISO/ROM em duas pastas diferentes (ex.: God of War II em D:\Torrents\Jogos e dentro de PCSX2)
        let dedup_key = format!("{}:{}", g.launcher.to_lowercase(), tk);
        if !seen_title_keys.insert(dedup_key) {
            continue;
        }
        out.push(g);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_rom_and_portable_titles() {
        assert_eq!(clean_game_title("DOWNHILL DOMINATION-BR.iso"), "Downhill Domination");
        assert_eq!(clean_game_title("God of war II (BR).iso"), "God of war II");
        assert_eq!(clean_game_title("The Last of Us PTBR [BCUS98174].iso"), "The Last of Us");
        assert_eq!(
            clean_game_title("The Simpsons_ Hit & Run (port) [018fcc923d8d0000].nsp"),
            "The Simpsons Hit & Run"
        );
        assert_eq!(clean_game_title("Adera v.0.0.7"), "Adera");
        assert_eq!(clean_game_title("Bloodborne.iso"), "Bloodborne");
    }

    #[test]
    fn classifies_iso_headers_accurately() {
        let mut ps2 = vec![0u8; 0x9000];
        ps2[0x8001..0x8006].copy_from_slice(b"CD001");
        ps2[0x8008..0x8013].copy_from_slice(b"PLAYSTATION");
        assert_eq!(classify_iso_bytes(&ps2, &[], "God of War II.iso"), DiscPlatform::Ps2);

        let mut ps3 = vec![0u8; 0x9000];
        ps3[0x8001..0x8006].copy_from_slice(b"CD001");
        ps3[0x8028..0x8031].copy_from_slice(b"PS3VOLUME");
        assert_eq!(classify_iso_bytes(&ps3, &[], "The Last of Us.iso"), DiscPlatform::Ps3);

        let mut ps4 = vec![0u8; 0x9000];
        ps4[0x8001..0x8006].copy_from_slice(b"CD001");
        ps4[0x8008..0x8011].copy_from_slice(b"WINDOWS  ");
        assert_eq!(classify_iso_bytes(&ps4, b"\0Bloodborne_windows\0CUSA03173\0", "Bloodborne.iso"), DiscPlatform::Ps4);

        let mut pc = vec![0u8; 0x9000];
        pc[0x8001..0x8006].copy_from_slice(b"CD001");
        pc[0x8008..0x800D].copy_from_slice(b"WIN32");
        assert_eq!(classify_iso_bytes(&pc, &[], "Poly Bridge 3.iso"), DiscPlatform::PcSetup);
    }

    #[test]
    fn parses_sony_param_sfo() {
        // Minimal valid \0PSF with TITLE="Bloodborne" and TITLE_ID="CUSA03173"
        let mut sfo = Vec::new();
        sfo.extend_from_slice(b"\x00PSF");
        sfo.extend_from_slice(&[1, 1, 0, 0]);
        let key_off: u32 = 20 + 2 * 16; // 52
        let keys = b"TITLE\0TITLE_ID\0";
        let data_off: u32 = key_off + keys.len() as u32;
        let v1 = b"Bloodborne\0";
        let v2 = b"CUSA03173\0";
        sfo.extend_from_slice(&key_off.to_le_bytes());
        sfo.extend_from_slice(&data_off.to_le_bytes());
        sfo.extend_from_slice(&2u32.to_le_bytes());
        // Entry 0: TITLE
        sfo.extend_from_slice(&0u16.to_le_bytes());
        sfo.extend_from_slice(&0x0204u16.to_le_bytes());
        sfo.extend_from_slice(&(v1.len() as u32).to_le_bytes());
        sfo.extend_from_slice(&(v1.len() as u32).to_le_bytes());
        sfo.extend_from_slice(&0u32.to_le_bytes());
        // Entry 1: TITLE_ID
        sfo.extend_from_slice(&6u16.to_le_bytes());
        sfo.extend_from_slice(&0x0204u16.to_le_bytes());
        sfo.extend_from_slice(&(v2.len() as u32).to_le_bytes());
        sfo.extend_from_slice(&(v2.len() as u32).to_le_bytes());
        sfo.extend_from_slice(&(v1.len() as u32).to_le_bytes());
        sfo.extend_from_slice(keys);
        sfo.extend_from_slice(v1);
        sfo.extend_from_slice(v2);

        let kv = parse_param_sfo(&sfo).expect("valid sfo");
        assert_eq!(kv.get("TITLE").map(String::as_str), Some("Bloodborne"));
        assert_eq!(kv.get("TITLE_ID").map(String::as_str), Some("CUSA03173"));
    }

    #[test]
    fn smoke_detects_local_emulators_fast() {
        let cfg = LibraryIntegrationsConfig::default();
        let t0 = std::time::Instant::now();
        let found = detect_all(&cfg, &[]);
        let ms = t0.elapsed().as_millis();
        println!("Emulators/local detected {} games in {}ms", found.len(), ms);
        for g in found.iter() {
            println!("  [{}] {} | exe={:?}", g.launcher, g.name, g.exe_path);
        }
    }
}
