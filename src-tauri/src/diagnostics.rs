//! Diagnóstico do PC: hardware, configurações do Windows e recomendações com nota 0-100.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::process::Command;
use winreg::enums::*;
use winreg::RegKey;
use wmi::{Variant, WMIConnection};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Cpu {
    pub name: String,
    pub cores: u64,
    pub threads: u64,
    pub max_mhz: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Gpu {
    pub name: String,
    pub vendor: String,
    pub vram_mb: u64,
    pub driver_version: String,
    pub driver_date: String,
    pub resolution: String,
    pub refresh_hz: u64,
    pub max_refresh_hz: u64,
    /// Maior janela PCIe BAR alocada pelo Windows (MB). >512 MB indica Resizable BAR / SAM ativo.
    pub rebar_mb: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RamStick {
    pub slot: String,
    pub capacity_gb: f64,
    pub manufacturer: String,
    pub part_number: String,
    pub speed_mts: u64,
    pub configured_mts: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Ram {
    pub total_gb: f64,
    pub kind: String,
    pub configured_mts: u64,
    pub rated_mts: u64,
    pub sticks: Vec<RamStick>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Disk {
    pub name: String,
    pub kind: String,
    pub size_gb: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Volume {
    pub letter: String,
    pub size_gb: f64,
    pub free_gb: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Hardware {
    pub cpu: Cpu,
    pub gpus: Vec<Gpu>,
    pub ram: Ram,
    pub motherboard: String,
    pub bios: String,
    pub os: String,
    pub disks: Vec<Disk>,
    pub volumes: Vec<Volume>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Check {
    pub id: String,
    pub category: String,
    pub title: String,
    pub detail: String,
    /// "problema" | "ok" | "info"
    pub status: String,
    /// "alto" | "médio" | "baixo"
    pub impact: String,
    pub penalty: u32,
    pub how_to: Vec<String>,
    /// Pode ser aplicado com 1 clique pelo VONRYX com backup e reversão
    #[serde(default)]
    pub fixable: bool,
    /// Se aplicar/reverter este item exige reiniciar o PC (ex.: HAGS)
    #[serde(default)]
    pub requires_reboot: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnosis {
    pub generated_at: String,
    pub score: u32,
    pub hardware: Hardware,
    pub checks: Vec<Check>,
}

// ---------- Helpers WMI ----------

type Row = HashMap<String, Variant>;

fn q(con: &WMIConnection, query: &str) -> Vec<Row> {
    con.raw_query(query).unwrap_or_default()
}

fn s(r: &Row, k: &str) -> String {
    match r.get(k) {
        Some(Variant::String(v)) => v.trim().to_string(),
        Some(v) => n_opt(v).map(|n| n.to_string()).unwrap_or_default(),
        None => String::new(),
    }
}

fn n_opt(v: &Variant) -> Option<u64> {
    Some(match v {
        Variant::String(x) => x.trim().parse().ok()?,
        Variant::I1(x) => *x as u64,
        Variant::I2(x) => *x as u64,
        Variant::I4(x) => *x as u64,
        Variant::I8(x) => *x as u64,
        Variant::UI1(x) => *x as u64,
        Variant::UI2(x) => *x as u64,
        Variant::UI4(x) => *x as u64,
        Variant::UI8(x) => *x,
        Variant::R4(x) => *x as u64,
        Variant::R8(x) => *x as u64,
        _ => return None,
    })
}

fn n(r: &Row, k: &str) -> u64 {
    r.get(k).and_then(n_opt).unwrap_or(0)
}

fn gb(bytes: u64) -> f64 {
    (bytes as f64 / 1_073_741_824.0 * 10.0).round() / 10.0
}

fn reg_dword(root: winreg::HKEY, path: &str, name: &str) -> Option<u32> {
    RegKey::predef(root).open_subkey(path).ok()?.get_value::<u32, _>(name).ok()
}

/// "20250115000000.000000-000" -> "2025-01-15"
fn wmi_date(d: &str) -> String {
    if d.len() >= 8 {
        format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8])
    } else {
        d.to_string()
    }
}

// ---------- Coleta ----------

fn collect_hardware(con: &WMIConnection) -> Hardware {
    let mut hw = Hardware::default();

    if let Some(r) = q(con, "SELECT Name, NumberOfCores, NumberOfLogicalProcessors, MaxClockSpeed FROM Win32_Processor").first() {
        hw.cpu = Cpu {
            name: s(r, "Name"),
            cores: n(r, "NumberOfCores"),
            threads: n(r, "NumberOfLogicalProcessors"),
            max_mhz: n(r, "MaxClockSpeed"),
        };
    }

    let vram = vram_from_registry();
    for r in q(con, "SELECT Name, PNPDeviceID, DriverVersion, DriverDate, CurrentHorizontalResolution, CurrentVerticalResolution, CurrentRefreshRate, MaxRefreshRate, AdapterRAM FROM Win32_VideoController") {
        let name = s(&r, "Name");
        let low = name.to_lowercase();
        if low.contains("basic display") || low.contains("virtual") || low.contains("parsec") || low.contains("meta") {
            continue;
        }
        let vendor = if low.contains("nvidia") || low.contains("geforce") || low.contains("rtx") {
            "NVIDIA"
        } else if low.contains("amd") || low.contains("radeon") {
            "AMD"
        } else if low.contains("intel") || low.contains("arc") {
            "Intel"
        } else {
            "Outro"
        };
        let w = n(&r, "CurrentHorizontalResolution");
        let h = n(&r, "CurrentVerticalResolution");
        let pnp_id = s(&r, "PNPDeviceID");
        let rebar_mb = (!pnp_id.is_empty()).then(|| gpu_max_bar_mb(&pnp_id)).flatten();
        hw.gpus.push(Gpu {
            vram_mb: vram.get(&name).copied().unwrap_or(n(&r, "AdapterRAM") / 1_048_576),
            name,
            vendor: vendor.into(),
            driver_version: s(&r, "DriverVersion"),
            driver_date: wmi_date(&s(&r, "DriverDate")),
            resolution: if w > 0 { format!("{w}x{h}") } else { String::new() },
            refresh_hz: n(&r, "CurrentRefreshRate"),
            max_refresh_hz: n(&r, "MaxRefreshRate"),
            rebar_mb,
        });
    }
    // GPU dedicada primeiro (mais VRAM)
    hw.gpus.sort_by(|a, b| b.vram_mb.cmp(&a.vram_mb));

    let mut kind_code = 0;
    for r in q(con, "SELECT Capacity, Speed, ConfiguredClockSpeed, SMBIOSMemoryType, Manufacturer, PartNumber, DeviceLocator FROM Win32_PhysicalMemory") {
        kind_code = n(&r, "SMBIOSMemoryType");
        hw.ram.sticks.push(RamStick {
            slot: s(&r, "DeviceLocator"),
            capacity_gb: gb(n(&r, "Capacity")),
            manufacturer: s(&r, "Manufacturer"),
            part_number: s(&r, "PartNumber"),
            speed_mts: n(&r, "Speed"),
            configured_mts: n(&r, "ConfiguredClockSpeed"),
        });
    }
    hw.ram.total_gb = (hw.ram.sticks.iter().map(|s| s.capacity_gb).sum::<f64>() * 10.0).round() / 10.0;
    hw.ram.kind = match kind_code {
        24 => "DDR3",
        26 => "DDR4",
        34 => "DDR5",
        _ => "Desconhecida",
    }
    .into();
    hw.ram.configured_mts = hw.ram.sticks.iter().map(|s| s.configured_mts).min().unwrap_or(0);
    hw.ram.rated_mts = hw
        .ram
        .sticks
        .iter()
        .map(|s| rated_speed_from_part(&s.part_number).unwrap_or(s.speed_mts).max(s.speed_mts))
        .min()
        .unwrap_or(0);

    if let Some(r) = q(con, "SELECT Manufacturer, Product FROM Win32_BaseBoard").first() {
        hw.motherboard = format!("{} {}", s(r, "Manufacturer"), s(r, "Product")).trim().into();
    }
    if let Some(r) = q(con, "SELECT SMBIOSBIOSVersion, ReleaseDate FROM Win32_BIOS").first() {
        hw.bios = format!("{} ({})", s(r, "SMBIOSBIOSVersion"), wmi_date(&s(r, "ReleaseDate")));
    }
    if let Some(r) = q(con, "SELECT Caption, BuildNumber FROM Win32_OperatingSystem").first() {
        hw.os = format!("{} (build {})", s(r, "Caption"), s(r, "BuildNumber"));
    }
    for r in q(con, "SELECT DeviceID, Size, FreeSpace FROM Win32_LogicalDisk WHERE DriveType = 3") {
        hw.volumes.push(Volume {
            letter: s(&r, "DeviceID"),
            size_gb: gb(n(&r, "Size")),
            free_gb: gb(n(&r, "FreeSpace")),
        });
    }
    if let Ok(storage) = WMIConnection::with_namespace_path("ROOT\\Microsoft\\Windows\\Storage") {
        for r in q(&storage, "SELECT FriendlyName, MediaType, BusType, Size FROM MSFT_PhysicalDisk") {
            let kind = match (n(&r, "BusType"), n(&r, "MediaType")) {
                (7, 4) => "SSD (USB)",
                (7, 3) => "HDD (USB)",
                (7, _) => "Externo (USB)",
                (17, _) => "SSD NVMe",
                (_, 4) => "SSD SATA",
                (_, 3) => "HDD",
                _ => "Desconhecido",
            };
            hw.disks.push(Disk { name: s(&r, "FriendlyName"), kind: kind.into(), size_gb: gb(n(&r, "Size")) });
        }
    }
    hw
}

/// VRAM real (o AdapterRAM do WMI é limitado a 4 GB).
fn vram_from_registry() -> HashMap<String, u64> {
    let mut out = HashMap::new();
    let path = "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let Ok(class) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(path) else { return out };
    for sub in class.enum_keys().flatten() {
        let Ok(k) = class.open_subkey(&sub) else { continue };
        let (Ok(desc), Ok(mem)) = (
            k.get_value::<String, _>("DriverDesc"),
            k.get_value::<u64, _>("HardwareInformation.qwMemorySize"),
        ) else {
            continue;
        };
        out.insert(desc, mem / 1_048_576);
    }
    out
}

/// Consulta os recursos de memória PCIe alocados à GPU via `cfgmgr32.dll` (mesma API do Gerenciador de Dispositivos).
/// Sem ReBAR/SAM o BAR fica limitado a 256 MB; com ReBAR ativo aparece um `ResType_MemLarge` (>= 1 GB, normalmente igual à VRAM).
fn gpu_max_bar_mb(pnp_device_id: &str) -> Option<u64> {
    #[link(name = "cfgmgr32")]
    unsafe extern "system" {
        fn CM_Locate_DevNodeW(pdn_dev_inst: *mut u32, p_device_id: *const u16, ul_flags: u32) -> u32;
        fn CM_Get_First_Log_Conf(plc_log_conf: *mut usize, dn_dev_inst: u32, ul_flags: u32) -> u32;
        fn CM_Get_Next_Res_Des(
            prd_res_des: *mut usize,
            rd_res_des: usize,
            for_resource: u32,
            p_resource_id: *mut u32,
            ul_flags: u32,
        ) -> u32;
        fn CM_Get_Res_Des_Data_Size(pul_size: *mut u32, rd_res_des: usize, ul_flags: u32) -> u32;
        fn CM_Get_Res_Des_Data(rd_res_des: usize, buffer: *mut u8, buffer_len: u32, ul_flags: u32) -> u32;
        fn CM_Free_Res_Des_Handle(rd_res_des: usize) -> u32;
        fn CM_Free_Log_Conf_Handle(lc_log_conf: usize) -> u32;
    }
    const ALLOC_LOG_CONF: u32 = 2;
    const RES_TYPE_ALL: u32 = 0;
    const RES_TYPE_MEM: u32 = 1;
    const RES_TYPE_MEM_LARGE: u32 = 7;

    let wide: Vec<u16> = pnp_device_id.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut dev_inst: u32 = 0;
        if CM_Locate_DevNodeW(&mut dev_inst, wide.as_ptr(), 0) != 0 {
            return None;
        }
        let mut log_conf: usize = 0;
        if CM_Get_First_Log_Conf(&mut log_conf, dev_inst, ALLOC_LOG_CONF) != 0 {
            return None;
        }
        let mut max_mb: Option<u64> = None;
        let mut cur = log_conf;
        let mut next: usize = 0;
        let mut res_id: u32 = 0;
        while CM_Get_Next_Res_Des(&mut next, cur, RES_TYPE_ALL, &mut res_id, 0) == 0 {
            if cur != log_conf {
                CM_Free_Res_Des_Handle(cur);
            }
            cur = next;
            if res_id == RES_TYPE_MEM || res_id == RES_TYPE_MEM_LARGE {
                let mut sz: u32 = 0;
                if CM_Get_Res_Des_Data_Size(&mut sz, cur, 0) == 0 && sz >= 24 {
                    let mut buf = vec![0u8; sz as usize];
                    if CM_Get_Res_Des_Data(cur, buf.as_mut_ptr(), sz, 0) == 0 {
                        let base = u64::from_le_bytes(buf[8..16].try_into().unwrap());
                        let end = u64::from_le_bytes(buf[16..24].try_into().unwrap());
                        if end >= base {
                            let mb = end.saturating_sub(base).saturating_add(1) / 1_048_576;
                            max_mb = Some(max_mb.map_or(mb, |prev| prev.max(mb)));
                        }
                    }
                }
            }
        }
        if cur != log_conf {
            CM_Free_Res_Des_Handle(cur);
        }
        CM_Free_Log_Conf_Handle(log_conf);
        max_mb
    }
}

/// Tenta extrair a velocidade nominal (XMP/EXPO) do part number, ex.: CMK16GX4M2B3200C16 -> 3200.
fn rated_speed_from_part(part: &str) -> Option<u64> {
    const SPEEDS: &[u64] = &[
        8000, 7600, 7200, 7000, 6800, 6600, 6400, 6200, 6000, 5600, 5200, 4800, 4600, 4400, 4266, 4133,
        4000, 3866, 3800, 3733, 3600, 3466, 3400, 3333, 3200, 3000, 2933, 2800, 2666,
    ];
    let p = part.to_uppercase();
    SPEEDS.iter().copied().find(|sp| p.contains(&sp.to_string()))
}

fn active_power_plan() -> (String, String) {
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
        .to_string();
    (guid, name)
}

// ---------- Análise ----------

fn check(id: &str, cat: &str, title: &str, detail: String, problem: bool, impact: &str, penalty: u32, how: &[&str]) -> Check {
    Check {
        id: id.into(),
        category: cat.into(),
        title: title.into(),
        detail,
        status: if problem { "problema" } else { "ok" }.into(),
        impact: impact.into(),
        penalty: if problem { penalty } else { 0 },
        how_to: if problem { how.iter().map(|s| s.to_string()).collect() } else { vec![] },
        fixable: crate::tweaks::is_fixable(id),
        requires_reboot: crate::tweaks::requires_reboot(id),
    }
}

fn analyze(hw: &Hardware) -> Vec<Check> {
    let mut c = Vec::new();
    let ram = &hw.ram;

    // XMP / EXPO
    if ram.configured_mts > 0 {
        let xmp_off = ram.rated_mts > ram.configured_mts + 100
            || (ram.kind == "DDR4" && ram.configured_mts <= 2666)
            || (ram.kind == "DDR5" && ram.configured_mts <= 4800);
        let profile = if hw.cpu.name.contains("AMD") && ram.kind == "DDR5" { "EXPO" } else { "XMP/DOCP" };
        let target = if ram.rated_mts > ram.configured_mts { format!(" (nominal: {} MT/s)", ram.rated_mts) } else { String::new() };
        c.push(check(
            "ram_xmp", "BIOS", &format!("Perfil de memória {profile}"),
            format!("Memória {} rodando a {} MT/s{target}", ram.kind, ram.configured_mts),
            xmp_off, "alto", 15,
            &["Reinicie o PC e entre na BIOS (Del ou F2 na inicialização)",
              "Procure por XMP, DOCP ou EXPO (geralmente em 'AI Tweaker', 'OC' ou 'Extreme Tweaker')",
              "Selecione o Perfil 1, salve (F10) e reinicie",
              "Ganho típico: 5–15% de FPS e 1% low mais estável"],
        ));
    }

    // Dual channel
    let sticks = ram.sticks.len();
    c.push(check(
        "ram_dual", "Hardware", "Memória em dual channel",
        format!("{sticks} pente(s) instalado(s), {} GB no total", ram.total_gb),
        sticks == 1, "alto", 15,
        &["Com 1 pente só, a memória roda em single channel (metade da banda)",
          "Instale um segundo pente idêntico (mesma capacidade/velocidade)",
          "Use os slots indicados no manual da placa-mãe (geralmente A2 e B2)"],
    ));

    // Quantidade de RAM
    c.push(check(
        "ram_size", "Hardware", "Quantidade de memória RAM",
        format!("{} GB instalados", ram.total_gb),
        ram.total_gb > 0.0 && ram.total_gb < 15.0, "médio", 10,
        &["Jogos atuais recomendam 16 GB; 32 GB é o ideal para jogar com Discord/navegador abertos"],
    ));

    // Plano de energia
    let (guid, plan_name) = active_power_plan();
    let power_saver = guid == "a1841308-3541-4fab-bc81-f71556f20b4a";
    c.push(check(
        "power_plan", "Windows", "Plano de energia",
        format!("Plano ativo: {}", if plan_name.is_empty() { "desconhecido".into() } else { plan_name }),
        power_saver, "médio", 8,
        &["Painel de Controle > Opções de Energia", "Selecione 'Equilibrado' ou 'Alto desempenho'"],
    ));

    // Modo de Jogo
    let game_mode = reg_dword(HKEY_CURRENT_USER, "Software\\Microsoft\\GameBar", "AutoGameModeEnabled").unwrap_or(1);
    c.push(check(
        "game_mode", "Windows", "Modo de Jogo do Windows",
        format!("Modo de Jogo {}", if game_mode == 1 { "ativado" } else { "desativado" }),
        game_mode == 0, "baixo", 3,
        &["Configurações > Jogos > Modo de Jogo > Ativar"],
    ));

    // HAGS
    let hags = reg_dword(HKEY_LOCAL_MACHINE, "SYSTEM\\CurrentControlSet\\Control\\GraphicsDrivers", "HwSchMode");
    c.push(check(
        "hags", "Windows", "Agendamento de GPU acelerado por hardware",
        format!("HAGS {}", match hags { Some(2) => "ativado", Some(1) => "desativado", _ => "padrão do sistema" }),
        hags == Some(1), "baixo", 3,
        &["Configurações > Sistema > Tela > Elementos gráficos > Alterar configurações padrão",
          "Ative 'Agendamento de GPU acelerado por hardware' e reinicie",
          "Obrigatório para DLSS Frame Generation (NVIDIA RTX 40/50)"],
    ));

    // Gravação em segundo plano (Game DVR)
    let dvr = reg_dword(HKEY_CURRENT_USER, "Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR", "AppCaptureEnabled").unwrap_or(0);
    c.push(check(
        "game_dvr", "Windows", "Gravação em segundo plano do Xbox Game Bar",
        format!("Captura em segundo plano {}", if dvr == 1 { "ligada" } else { "desligada" }),
        dvr == 1, "médio", 5,
        &["Configurações > Jogos > Capturas", "Desative 'Gravar o que aconteceu'"],
    ));

    // VBS / Integridade de memória
    let hvci = reg_dword(
        HKEY_LOCAL_MACHINE,
        "SYSTEM\\CurrentControlSet\\Control\\DeviceGuard\\Scenarios\\HypervisorEnforcedCodeIntegrity",
        "Enabled",
    )
    .unwrap_or(0);
    let mut vbs = check(
        "hvci", "Windows", "Integridade de memória (VBS)",
        format!("Integridade de memória {}", if hvci == 1 { "ativada" } else { "desativada" }),
        hvci == 1, "médio", 4,
        &["Segurança do Windows > Segurança do dispositivo > Isolamento de núcleo",
          "Desativar 'Integridade de memória' pode render 5–10% de FPS em alguns jogos",
          "⚠️ Reduz uma camada de proteção do Windows — decisão sua. Alguns anti-cheats exigem que fique ligada."],
    );
    if hvci == 1 {
        vbs.status = "info".into();
    }
    c.push(vbs);

    // GPU: taxa de atualização e driver
    if let Some(g) = hw.gpus.first() {
        c.push(check(
            "refresh", "Windows", "Taxa de atualização do monitor",
            format!("{} Hz em uso{}", g.refresh_hz, if g.max_refresh_hz > g.refresh_hz { format!(" (suporta até {} Hz)", g.max_refresh_hz) } else { String::new() }),
            g.max_refresh_hz > g.refresh_hz + 5 && g.refresh_hz > 0, "alto", 10,
            &["Configurações > Sistema > Tela > Configurações avançadas de tela",
              "Em 'Escolher uma taxa de atualização', selecione o valor máximo"],
        ));
        let old_driver = chrono::NaiveDate::parse_from_str(&g.driver_date, "%Y-%m-%d")
            .map(|d| (chrono::Local::now().date_naive() - d).num_days() > 180)
            .unwrap_or(false);
        let app = match g.vendor.as_str() {
            "NVIDIA" => "Abra o app NVIDIA ou acesse nvidia.com/drivers",
            "AMD" => "Abra o AMD Software: Adrenalin Edition > Drivers e software",
            _ => "Baixe o driver mais recente no site do fabricante",
        };
        c.push(check(
            "gpu_driver", "Driver", "Driver de vídeo atualizado",
            format!("{} — driver {} de {}", g.name, g.driver_version, g.driver_date),
            old_driver, "médio", 7,
            &[app, "Drivers novos trazem otimizações específicas para jogos recentes"],
        ));
    }

    // Disco do sistema
    if let Some(v) = hw.volumes.iter().find(|v| v.letter.eq_ignore_ascii_case("C:")) {
        let pct = if v.size_gb > 0.0 { v.free_gb / v.size_gb * 100.0 } else { 100.0 };
        c.push(check(
            "disk_free", "Windows", "Espaço livre no disco do sistema",
            format!("C: com {:.0} GB livres de {:.0} GB ({pct:.0}%)", v.free_gb, v.size_gb),
            pct < 10.0, "médio", 6,
            &["Configurações > Sistema > Armazenamento > Recomendações de limpeza",
              "Ative o 'Sensor de Armazenamento'", "SSD muito cheio perde velocidade e aumenta stutters"],
        ));
    }
    let has_hdd = hw.disks.iter().any(|d| d.kind == "HDD");
    if has_hdd {
        c.push(Check {
            id: "hdd".into(),
            category: "Hardware".into(),
            title: "Jogos em HD mecânico".into(),
            detail: "Há um HD mecânico no PC — jogos instalados nele carregam devagar e travam ao abrir áreas novas".into(),
            status: "info".into(),
            impact: "médio".into(),
            penalty: 0,
            how_to: vec!["Mantenha os jogos em SSD (NVMe de preferência)".into()],
            fixable: false,
            requires_reboot: false,
        });
    }

    // Resizable BAR / Smart Access Memory (leitura real do maior intervalo de memória PCIe da GPU)
    if let Some(g) = hw.gpus.first() {
        let is_sam = g.vendor == "AMD" && hw.cpu.name.contains("AMD");
        let label = if is_sam {
            "Resizable BAR / Smart Access Memory"
        } else {
            "Resizable BAR"
        };
        match g.rebar_mb {
            Some(bar_mb) if bar_mb >= 1024 => {
                let gb_val = bar_mb as f64 / 1024.0;
                let size_str = if (gb_val - gb_val.round()).abs() < 0.05 {
                    format!("{:.0} GB", gb_val)
                } else {
                    format!("{:.1} GB", gb_val)
                };
                c.push(check(
                    "rebar",
                    "BIOS",
                    label,
                    format!("Ativado — intervalo PCIe de {size_str} mapeado na {}", g.name),
                    false,
                    "médio",
                    8,
                    &[],
                ));
            }
            Some(bar_mb) if g.vram_mb >= 4096 => {
                c.push(check(
                    "rebar",
                    "BIOS",
                    label,
                    format!(
                        "Desativado — janela PCIe limitada a {bar_mb} MB (GPU possui {:.0} GB de VRAM)",
                        g.vram_mb as f64 / 1024.0
                    ),
                    true,
                    "médio",
                    8,
                    &[
                        "Reinicie o PC e entre na BIOS (Del ou F2)",
                        "Ative 'Above 4G Decoding' e 'Re-Size BAR Support'",
                        "Exige inicialização UEFI (CSM desativado)",
                        "Ganho típico: 0–12% de FPS dependendo do jogo",
                    ],
                ));
            }
            _ => {
                c.push(Check {
                    id: "rebar".into(),
                    category: "BIOS".into(),
                    title: label.into(),
                    detail: "Não foi possível ler o intervalo PCIe desta GPU — verifique na BIOS".into(),
                    status: "info".into(),
                    impact: "médio".into(),
                    penalty: 0,
                    how_to: vec![
                        "Na BIOS, ative 'Above 4G Decoding' e 'Re-Size BAR Support'".into(),
                        "Exige modo UEFI (CSM desativado)".into(),
                    ],
                    fixable: false,
                    requires_reboot: false,
                });
            }
        }
    }
    c
}

pub fn run() -> Result<Diagnosis, String> {
    let con = WMIConnection::new().map_err(|e| format!("Falha ao conectar no WMI: {e}"))?;
    let hardware = collect_hardware(&con);
    let checks = analyze(&hardware);
    let penalty: u32 = checks.iter().map(|c| c.penalty).sum();
    Ok(Diagnosis {
        generated_at: chrono::Local::now().to_rfc3339(),
        score: 100u32.saturating_sub(penalty),
        hardware,
        checks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_number_speed() {
        assert_eq!(rated_speed_from_part("CMK16GX4M2B3200C16"), Some(3200));
        assert_eq!(rated_speed_from_part("F4-3600C16-8GVKC"), Some(3600));
        assert_eq!(rated_speed_from_part("KF560C36-16"), None);
    }

    #[test]
    fn diagnosis_runs() {
        let d = run().unwrap();
        println!("{}", serde_json::to_string_pretty(&d).unwrap());
        assert!(!d.hardware.cpu.name.is_empty());
    }
}
