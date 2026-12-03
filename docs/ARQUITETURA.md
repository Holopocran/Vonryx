# VONRYX — Arquitetura Técnica

Documento de referência técnica da versão **`v0.3 · Build 1` (`0.3.1`)** em `C:\Dev\VONRYX`.

---

## 1. Visão Geral da Stack

| Camada | Tecnologia | Papel |
| :--- | :--- | :--- |
| **Desktop Shell** | Tauri 2 (`tray-icon`, `tauri-plugin-opener`, `tauri-plugin-updater`) | Janela frameless customizada, ícone na bandeja, IPC seguro, auto-update Ed25519 e janela secundária de overlay |
| **Backend Nativo** | Rust (Edition 2024) + FFI Win32 (`user32`, `cfgmgr32`, `comdlg32`, `winhttp`, `pdh`, `advapi32`, `kernel32`) | Diagnóstico, otimização de Windows e jogos, captura PresentMon, telemetria PDH, overlay, auto-update e geração de HTML |
| **Frontend Principal** | React 19 + TypeScript + Vite 8 | Interface principal (`App.tsx`), temas duais (`purple-orange` / `crimson-cyan`), animações (`MonolithMark.tsx`), View Transitions e gráficos SVG |
| **Frontend Overlay** | React 19 (`OverlayApp.tsx` + `overlay.css`) | HUD transparente click-through renderizado em janela WebView2 lazy dedicada (`index.html#overlay`) |
| **Motor de Frames** | Intel PresentMon 2.6.0 (`externalBin`, MIT) | Captura ETW de frames/frametimes sem injeção de DLL (100% compatível com anti-cheats) |
| **Instalador & Release** | NSIS (`perMachine`, PT-BR / EN, `icon.ico` DIB32 + `header.bmp` + `sidebar.bmp`) + GitHub Actions (`release.yml`) | Instala em `Program Files`, empacota PresentMon, registra tarefa agendada elevada via `hooks.nsh` e publica automaticamente artefatos assinados (`latest.json` + `.sig`, `releaseDraft: false`) |

### Dependências Rust (`src-tauri/Cargo.toml`)
Mantido deliberadamente enxuto (**10 crates** diretos) — rede HTTP de metadados (`winhttp.dll`), diálogo de arquivos (`comdlg32.dll`), ReBAR PCIe (`cfgmgr32.dll`), display Hz (`user32.dll`), PDH GPU/VRAM (`pdh.dll`) e hotkeys (`user32.dll`) usam APIs nativas do Windows via FFI:
- `tauri` (`tray-icon`), `tauri-plugin-opener`, `tauri-plugin-updater`
- `serde`, `serde_json`
- `wmi`, `winreg`, `sysinfo`, `is_elevated`, `chrono`

---

## 2. Mapa de Módulos do Backend (`src-tauri/src/`)

| Módulo | Responsabilidade |
| :--- | :--- |
| `main.rs` | Ponto de entrada Windows (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`), delega para `vonryx_lib::run()`. |
| `lib.rs` | Inicialização do Tauri, single-instance, panic hook + logs rotativos, redimensionamento adaptativo (`1460×780` em monitores ultrawide `aspect >= 2.0` vs. `1240×780` em 16:9), ícone na bandeja, disparo dos monitores e auto-update em background e registro dos **39 comandos IPC**. |
| `logger.rs` | Logger local rotativo (`%LOCALAPPDATA%\VONRYX\logs\vonryx.log`, até 3 arquivos × 2 MB), `std::panic::set_hook` global com backtrace e captura de erros da interface (`log_frontend_error`). |
| `single_instance.rs` | Mutex/Evento nomeado `Local\VONRYX_SHOW_WINDOW` com SDDL `"D:(A;;GA;;;AU)S:(ML;;NW;;;ME)"` + `AllowSetForegroundWindow(ASFW_ANY)` para que cliques não elevados no atalho acordem uma instância já aberta elevada na bandeja sem colidir o perfil do WebView2. |
| `diagnostics.rs` | Coleta hardware (CPU, GPU, VRAM real via Registro, RAM por pente + velocidade nominal via part number, placa-mãe, BIOS, SO, discos físicos distinguindo `BusType == 7` como USB e volumes) + 12 verificações com nota `0–100`. Usa `cfgmgr32.dll` (`CM_Locate_DevNodeW` + `CM_Get_First_Log_Conf(ALLOC_LOG_CONF)` + `ResType_MemLarge`) para ler a janela PCIe BAR real da GPU. |
| `tweaks.rs` | Aplica e reverte os **5 ajustes seguros do Windows** (`power_plan`, `game_mode`, `game_dvr`, `hags`, `refresh`). Usa `powercfg`, `winreg` (com UAC sob demanda para `HKLM` quando não elevado) e `user32.dll` (`EnumDisplaySettingsW` + `ChangeDisplaySettingsW` com `CDS_TEST` antes de `CDS_UPDATEREGISTRY`). Salva backup imutável em `tweaks_backup.json`. |
| `games.rs` | Detecta jogos instalados em **8 launchers** (Steam VDF ignorando SDK/Spacewar `480`, Epic Manifests, Ubisoft Connect Registro, GOG Registro, Rockstar Registro, Xbox `XboxGames`, EA app Registro, Battle.net) + jogos customizados (`custom_games.json`) + inicialização nativa por protocolo do launcher ou executável (`launch_game`). |
| `metadata.rs` | Enriquecimento nativo via `winhttp.dll`: Steam `IStoreBrowseService/GetItems/v1/` (capas 2x com hash + banners `hero_url` de jogos 2025/2026), Steam `appdetails` (PT-BR), Steam `storesearch` com filtro de similaridade de tokens (`>= 0.65`), GOG v2 API (`api.gog.com/v2/games/{id}`) e validação `HEAD` (`Content-Length >= 5000` para descartar placeholders cinza da Steam). Cache `schema_v = 2` em `metadata_cache.json`. |
| `game_optimizer.rs` | Motor de otimização por jogo com **10 formatos de parser/patcher** (`IniSection`, `XmlValueAttr`, `XmlTextTag`, `XmlCrimsonDesert`, `ValveKv`, `JsonCyberpunk`, `SpaceKv`, `QuotedSpaceKv`, `LuaTableCfg`, `RegistryHkcu`), **21 perfis dedicados + detector genérico Unreal Engine (`GameUserSettings.ini`)**, detecção de iGPU/pouca VRAM (`HwProfile::is_integrated_or_low_end` / `supports_frame_gen`), escala de resolução 720p/900p quando necessário, 3 presets (`quality`, `recommended`, `fps`), fluxo automático `Antes → Depois · <Perfil>` (`pending_after_label` consumido em `capture.rs::finish`), guarda de processo ativo, backup byte-a-byte em `game_backups/<id>/` e dicas por telemetria. |
| `capture.rs` | Loop leve de 3 s monitorando processos (`> 400 MB` RAM em auto-monitor ou `> 64 MB` quando aberto via **Jogar e medir**, com intenção explícita `LaunchMode::Measure` / `NoMeasure`). Elevado: executa PresentMon 2.6.0 com `--output_stdout` alimentando CSV e `LiveTracker` em memória. Não-elevado: lança helper PowerShell elevado com `--output_stdout` gravando o CSV com `FileShare.ReadWrite \| Delete` (zero lock exclusivo para o overlay) e encerramento limpo via arquivo `.stop` / `.done`. Integra `SysSampler` em paralelo para fallback anti-cheat. |
| `metrics.rs` | Parser de CSV PresentMon v1/v2 (agrupa por `SwapChainAddress` e escolhe o swapchain principal), calcula `gameplay_avg_fps` / `min_fps` / `max_fps` filtrando picos de telas de carregamento e menus 2D pela mediana, 1% Low, 0,1% Low, frametime médio/P99, stutters (`ft > 2.5 * mediana && ft > 25 ms`), gargalo (`GPU`/`CPU`/`Indefinido`) e linha do tempo reduzida a até 600 pontos. |
| `telemetry.rs` | Coletor de sistema zero-injeção via Windows PDH (`PdhAddEnglishCounterW` em `\GPU Engine(*engtype_3D)\Utilization Percentage` e `\GPU Adapter Memory(*)\Dedicated Usage`, reabrindo a cada ~30s para novos contextos 3D) + `sysinfo` CPU global. Gera `Metrics` em modo anti-cheat (`avg_fps == 0.0`, `gpu_busy_pct`, `cpu_avg_pct`, `vram_max_gb`, timeline de GPU %). |
| `overlay.rs` | Gerencia a janela secundária `overlay` (criação lazy, `WS_EX_TRANSPARENT \| WS_EX_TOOLWINDOW \| WS_EX_TOPMOST \| WS_EX_NOACTIVATE`), verifica foco real do jogo (`GetForegroundWindow` + `GetWindowThreadProcessId`), força `ShowWindow(SW_HIDE)` ao desativar/recolher, registra hotkeys globais Win32 (`Alt+Shift+O` e `Alt+Shift+P`), faz tail compartilhado (`SharedCsvTail`) no modo não-elevado e emite `overlay-telemetry` em tempo real. |
| `updater.rs` | Gerencia o `tauri-plugin-updater` com assinatura Ed25519: agenda checagem única 6s após o boot respeitando cooldown de 6h (`last_update_check.txt`) e pulando durante capturas, baixa automaticamente em segundo plano emitindo progresso (`updater-status`), aplica silenciosamente em 1,5s (`installMode: "quiet"` `/S /UPDATE /R`) encerrando o PresentMon limpo e reiniciando o app sozinho — ou adia via `try_install_deferred` caso um jogo esteja em captura. |
| `report.rs` | Consolida diagnóstico, tema ativo, metadados e sessões ordenadas por FPS médio e injeta o JSON sanitizado (`</` → `<\/`) no placeholder `/*__VONRYX_DATA__*/null` de `report-template/report.html`, gravando `VONRYX_Relatorio.html`. |
| `store.rs` | Leitura/escrita atômica (`.tmp` → `rename`) de todos os arquivos JSON sob `%LOCALAPPDATA%\VONRYX`. |

---

## 3. Comandos IPC (Tauri Commands) e Eventos

### Comandos Registrados (`src-tauri/src/lib.rs`)

| Grupo | Comandos |
| :--- | :--- |
| **Diagnóstico** | `run_diagnosis`, `get_diagnosis` |
| **Ajustes do Windows** | `list_applied_tweaks`, `apply_tweak`, `apply_all_safe_tweaks`, `revert_tweak`, `revert_all_tweaks` |
| **Otimizador por Jogo** | `list_optimized_games`, `get_game_optimization`, `apply_game_optimization`, `revert_game_optimization` |
| **Biblioteca & Launch** | `list_games`, `pick_game_exe`, `add_custom_game`, `remove_custom_game`, `launch_game`, `open_game_folder` |
| **Captura & Sessões** | `capture_status`, `start_capture`, `stop_capture`, `list_sessions`, `delete_session`, `label_session` |
| **Overlay** | `overlay_runtime`, `set_overlay_preview`, `trigger_overlay_stutter` |
| **Atualizações** | `get_update_status`, `check_for_updates`, `install_pending_update` |
| **Configuração & Relatório** | `get_config`, `set_config`, `generate_report`, `save_share_card`, `open_data_folder`, `open_logs_folder`, `get_recent_logs`, `log_frontend_error`, `get_autostart`, `set_autostart` |

### Eventos Emitidos do Backend para o Frontend
- `capture-status` — Estado da gravação (ativo, jogo, tempo, elevado, modo anti-cheat)
- `games-updated` — Atualização assíncrona da biblioteca à medida que capas/metadados chegam
- `config-updated` — Sincroniza mudanças de configuração (tema, estilo de overlay alterado por hotkey global `Alt+Shift+P`)
- `session-saved` / `session-error` — Resultado de sessão encerrada automaticamente ou manualmente
- `overlay-telemetry` / `overlay-config` — Streaming ao vivo de FPS, 1%/0,1% Low, frametime, histórico, GPU/CPU/VRAM e alerta de stutter para a janela do overlay
- `updater-status` — Estado do auto-update (`idle`, `checking`, `downloading`, `ready`, `installing`, `up_to_date`, `error`) com progresso em tempo real

---

## 4. Persistência Local (`%LOCALAPPDATA%\VONRYX\`)

```text
%LOCALAPPDATA%\VONRYX\
├── config.json                  # Preferências (auto_monitor, user_name, animations, theme, overlay)
├── last_update_check.txt        # Timestamp do cooldown de 6h das checagens automáticas de atualização
├── diagnosis.json               # Último diagnóstico do PC (hardware + checks + score)
├── custom_games.json            # Jogos adicionados manualmente pelo usuário
├── metadata_cache.json          # Cache v2 de capas, banners, gêneros, estúdio e ano
├── tweaks_backup.json           # Backup imutável dos ajustes do Windows aplicados pelo VONRYX
├── game_backups\
│   └── <game_id_seguro>\
│       ├── backup.json          # Metadados do preset aplicado + lista de arquivos/chaves
│       ├── primary.bak          # Cópia byte-a-byte do arquivo de config original do jogo
│       └── secondary.bak        # Cópia opcional (ex.: user.cfg do BF6)
├── sessions\
│   └── <session_id>.json        # Sessões salvas com métricas completas (in-game avg/min/max) e timeline
├── captures\                    # CSVs temporários do PresentMon e scripts relay (apagados após processamento)
├── cards\                       # Cards PNG 1200×675 compartilháveis gerados via "Compartilhar card"
└── reports\
    └── VONRYX_Relatorio.html    # Showcase HTML interativo gerado pelo botão "Gerar minha página"
```

---

## 5. Segurança, Anti-Cheat, Privilégios e Assinatura

1. **Zero injeção de DLL:** tanto o PresentMon (ETW) quanto o coletor PDH e o overlay transparente operam 100% fora do processo do jogo — seguros para EA Javelin, Vanguard, Easy Anti-Cheat, BattlEye e Ricochet.
2. **Elevação sem atrito:** o instalador NSIS (`src-tauri/nsis/hooks.nsh`) registra uma única vez a tarefa agendada elevada `VONRYX` (`--minimized`, `/RL HIGHEST`). Quando rodado sem instalação/elevação, o app funciona normalmente (inclusive com FPS ao vivo no overlay via helper PowerShell compartilhado) e solicita UAC apenas ao clicar em **Jogar e medir**, ativar **Iniciar com o Windows** ou aplicar **HAGS (`HKLM`)**.
3. **Atualizações verificadas criptograficamente (Ed25519):** a chave privada reside exclusivamente fora do repositório (`%USERPROFILE%\.tauri\vonryx.key` e secret `TAURI_SIGNING_PRIVATE_KEY` no GitHub Actions); o binário embarca apenas a chave pública (`tauri.conf.json`), rejeitando qualquer pacote alterado.
4. **Backup imutável:** tanto `tweaks.rs` quanto `game_optimizer.rs` gravam o estado original apenas na primeira modificação (`or_insert_with` / `existing_backup.is_none()`). Alternar entre perfis (`Recomendado` → `Máximo FPS` → `Qualidade`) nunca sobrescreve o backup original do usuário.
5. **Guarda de processo ativo:** `game_optimizer.rs` verifica via `sysinfo` se o jogo está aberto antes de aplicar ou reverter qualquer arquivo de configuração, impedindo que o jogo sobrescreva o arquivo ao sair.
6. **Escrita atômica & sanitização:** arquivos de configuração e JSONs são gravados em `.tmp` e renomeados; a injeção de dados no `report.html` escapa `</` para `<\/`.
