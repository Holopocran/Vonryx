# VONRYX — Arquitetura Técnica

Documento de referência técnica da versão **`v0.3.2` (`0.3.2-30`)** em `C:\Dev\VONRYX`.

---

## 1. Visão Geral da Stack

| Camada | Tecnologia | Papel |
| :--- | :--- | :--- |
| **Desktop Shell** | Tauri 2 (`tray-icon`, `tauri-plugin-opener`, `tauri-plugin-updater`) | Janela frameless customizada, ícone na bandeja com menu dinâmico de atualização, IPC seguro, auto-update Ed25519 e janela secundária de overlay |
| **Backend Nativo** | Rust (Edition 2024) + FFI Win32 (`user32`, `cfgmgr32`, `comdlg32`, `winhttp`, `pdh`, `advapi32`, `kernel32`, `shell32`, `winsqlite3`, `atiadlxx`, `nvml`) | Diagnóstico, otimização de Windows e jogos, sync de 13 bibliotecas PC, captura PresentMon, sensores nativos GPU/CPU, ponte read-only Afterburner/RTSS, overlay, auto-update e relatório HTML |
| **Frontend Principal** | React 19 + TypeScript + Vite 8 | Interface em grafite fosco (`App.tsx` + `App.css`, sistema Unslop), tema oficial único Roxo & Laranja, biblioteca estilo Playnite responsiva (16:9 a 32:9), `MonolithMark.tsx` e gráficos SVG precisos (`ResizeObserver` + `getScreenCTM`) |
| **Frontend Overlay** | React 19 (`OverlayApp.tsx` + `overlay.css`) | HUD transparente click-through (6 estilos incluindo `06 · Pro Telemetry`) renderizado em janela WebView2 lazy (`index.html#overlay`) |
| **Motor de Frames** | Intel PresentMon 2.6.0 (`externalBin`, MIT) | Captura ETW standby de frames/frametimes sem injeção de DLL (100% compatível com anti-cheats) |
| **Instalador & Release** | NSIS (`perMachine`, PT-BR / EN, `icon.ico` DIB32 + `header.bmp` + `sidebar.bmp`) + GitHub Actions (`release.yml`) | Instala em `Program Files`, empacota PresentMon, garante atalho no Menu Iniciar via `hooks.nsh` (sem `schtasks.exe`) e publica artefatos assinados (`latest.json` + `.sig`, `installMode: "passive"`, `releaseDraft: false`) |

### Dependências Rust (`src-tauri/Cargo.toml`)
Mantido deliberadamente enxuto (**10 crates** diretos) — rede HTTP (`winhttp.dll`), seletor de arquivos (`comdlg32.dll`), ReBAR PCIe (`cfgmgr32.dll`), display Hz (`user32.dll`), PDH (`pdh.dll`), elevação (`shell32.dll`), SQLite somente leitura (`winsqlite3.dll`), sensores AMD ADL2 / NVIDIA NVML e hotkeys (`user32.dll`) usam APIs nativas via FFI sem dependências pesadas e com **zero spawns de PowerShell**:
- `tauri` (`tray-icon`), `tauri-plugin-opener`, `tauri-plugin-updater`
- `serde`, `serde_json`
- `wmi`, `winreg`, `sysinfo`, `is_elevated`, `chrono`

---

## 2. Mapa de Módulos do Backend (`src-tauri/src/` — 21 módulos)

| Módulo | Responsabilidade |
| :--- | :--- |
| `main.rs` | Ponto de entrada Windows (`windows_subsystem = "windows"` em release), delega para `vonryx_lib::run()`. |
| `lib.rs` | Bootstrap Tauri, modo auxiliar `--capture-relay`, `take_reopen_after_update`, single-instance, janela adaptativa (`1460×780` em ultrawide `aspect >= 2.0` vs. `1240×780` em 16:9), ícone na bandeja com item dinâmico `"Atualizar VONRYX (...) e reiniciar"`, disparo do watcher de updates/monitor e registro dos **49 comandos IPC**. |
| `logger.rs` | Logger local rotativo (`%LOCALAPPDATA%\VONRYX\logs\vonryx.log`, até 3 arquivos × 2 MB), `std::panic::set_hook` global com backtrace e captura de erros do frontend (`log_frontend_error`). |
| `single_instance.rs` | Evento nomeado `Local\VONRYX_SHOW_WINDOW` com SDDL `"D:(A;;GA;;;AU)S:(ML;;NW;;;ME)"` + `AllowSetForegroundWindow(ASFW_ANY)` para acordar uma instância elevada na bandeja sem colisão do WebView2. |
| `win_elevate.rs` | Elevação 100% nativa Win32 via `ShellExecuteExW("runas")` com citação correta de argumentos e sem abrir janelas de console ou chamar PowerShell (`PowerShell spawns: 0`). |
| `sqlite_ro.rs` | Wrapper zero-dependency sobre `winsqlite3.dll` (`LoadLibraryW`/`GetProcAddress`) abrindo bancos SQLite estritamente em modo somente leitura (`SQLITE_OPEN_READONLY`) com fallback de cópia temporária se travado. |
| `library_sync.rs` | Integrações locais de bibliotecas PC (incluindo jogos não instalados): **Steam** (`appinfo.vdf` v39/v40/v41, `localconfig.vdf`, `librarycache`, SteamID64/API opcional), **Epic Games** (`catcache.bin` Base64 JSON), **GOG Galaxy** (`galaxy-2.0.db` via `sqlite_ro`), **Battle.net** (`Battle.net.config`), **Ubisoft Connect** (`configurations`), **Playnite** (leitor próprio em Rust de LiteDB v4 BSON exibido só se instalado), **EA app** (`InstallData`), **Riot Games**, **Amazon Games** e **itch.io**, mesclando sem duplicar jogos instalados. |
| `store_connectors.rs` | Conectores nativos opcionais por conta (**Xbox / PC Game Pass**, **Steam OpenID**, **Epic Games**, **GOG**, **EA app**, **Ubisoft Connect**, **Battle.net** e **Rockstar Games**) via janela WebView2 isolada (`WebviewUrl::External`, sem IPC Tauri) + WinHTTP nativo + proteção Windows DPAPI (`crypt32.dll`) para tokens de atualização — 100% independente de Playnite ou GOG Galaxy, gravando apenas o catálogo local em `%LOCALAPPDATA%\VONRYX\store_catalogs\`. |
| `games.rs` | Detecção de jogos instalados em **Steam**, **Epic**, **Ubisoft Connect**, **GOG**, **Rockstar**, **Xbox**, **EA app**, **Battle.net**, **Riot**, **Amazon**, **itch.io** e **Minecraft Java Edition** (`%APPDATA%\.minecraft` + SKlauncher/Prism/Modrinth/TLauncher/Oficial), além de jogos customizados (`custom_games.json`), abertura nativa (`launch_game`, incluindo redirecionador oficial Rockstar e `SKlauncher.jar`) e instalação em 1 clique (`install_game`). |
| `metadata.rs` | Enriquecimento paralelo via `winhttp.dll` com 6 fontes configuráveis: **Steam Store** (`IStoreBrowseService`, `appdetails`, `storesearch`), **Xbox / Microsoft Store** (lote único), **GOG Catalog**, **LaunchBox GamesDB**, **CheapShark** + chaves opcionais **SteamGridDB** e **RAWG.io**, além de validação `HEAD` e suporte a upload manual local. Cache em `metadata_cache.json`. |
| `diagnostics.rs` | Inventário de hardware (CPU, GPU, VRAM real, RAM por pente + velocidade nominal via part number, placa-mãe, BIOS, SO, discos diferenciando USB `BusType == 7` e volumes) + 12 verificações com nota `0–100` + leitura real de **ReBAR / SAM** via `cfgmgr32.dll` (`ResType_MemLarge`). |
| `tweaks.rs` | Aplica e reverte os **5 ajustes seguros do Windows** (`power_plan`, `game_mode`, `game_dvr`, `hags`, `refresh`) via `powercfg`, `winreg`/`win_elevate` e `user32.dll` (`EnumDisplaySettingsW` + `CDS_TEST` + `ChangeDisplaySettingsW`), com backup imutável em `tweaks_backup.json`. |
| `game_optimizer.rs` | Motor de otimização com **12 formatos de parser/patcher** (`IniSection`, `XmlValueAttr`, `XmlTextTag`, `XmlCrimsonDesert`, `SpaceKv`, `QuotedSpaceKv`, `ValveKv`, `JsonCyberpunk`, `LuaTableCfg`, `ColonKv`, `RegistryHkcu`, `WindowsGameBoost`), **24 perfis dedicados** + detector Unreal Engine + **Otimizador Universal Windows/Runtime para 100% dos jogos**, recomendação personalizada na 1ª abertura (`pick_best_preset`), tratamento de chaves CDO omitidas pela Unreal Engine, preservação do perfil salvo (`list_optimized_profiles`), fluxo `Antes → Depois · <Perfil>`, guarda de jogo aberto e backup byte-a-byte em `game_backups/<id>/`. |
| `hw_sensors.rs` | Leitura nativa de hardware via `atiadlxx.dll` (AMD ADL2), `nvml.dll` (NVIDIA NVML) e Win32/PDH: uso real de GPU %, temperatura, clock, potência (W), ventoinha (%), CPU clock/uso/temp e RAM usada/total. |
| `shared_mem.rs` | Leitura passiva somente leitura das áreas Shared Memory oficiais do **MSI Afterburner** (`MAHMSharedMemory`) e **RTSS** (`RTSSSharedMemoryV2`), fornecendo sensores/FPS/API gráfica sem injetar OSD fantasma (com limpeza preventiva `clear_rtss_osd()`). |
| `capture.rs` | Loop leve de 3 s mantendo sessão ETW standby do PresentMon 2.6.0 aberta desde o boot (captura jogos anti-cheat), buffer circular `32768`, janela `2000` frames, detecção de `javaw.exe` para Minecraft (ignorando SKlauncher), relay elevado nativo `--capture-relay` sem PowerShell, minimizar/restaurar janela estilo EA App (`restore_on_exit`) e desligamento seguro `stop_and_shutdown` / `resume_monitor` para atualizações. |
| `metrics.rs` | Parser CSV PresentMon v1/v2 (agrupado por `SwapChainAddress`), filtro de gameplay `in-game` (descartando loading/menus 2D pela mediana), 1%/0,1% Low, frametime médio/P99, stutters, gargalo e linha do tempo até 600 pontos. |
| `telemetry.rs` | Coletor zero-injeção via PDH (`PdhAddEnglishCounterW` independente do idioma do Windows) + `sysinfo` para enriquecer sessões e servir como fallback anti-cheat (GPU %, CPU %, VRAM máx e linha do tempo). |
| `overlay.rs` | Janela click-through `overlay` (criação lazy, foco real `GetForegroundWindow`, sem `backdrop-filter`, atualização 4 Hz, dimensões enxutas por estilo), hotkeys globais (`Alt+Shift+O` iniciando captura real no jogo em foco e `Alt+Shift+P` alternando os 6 estilos) e `shutdown_for_update`. |
| `updater.rs` | Atualização inteligente via `tauri-plugin-updater` (Ed25519): watcher contínuo (5 s após boot + polling a cada **15 min** por relógio de parede + checagem pós-jogo após 10 min, pausado durante capturas), download e verificação silenciosos até `state = "ready"`, aceitação explícita do usuário, agendamento opcional **Ao fechar o jogo** (`install_on_game_exit`), parada segura (`capture::stop_and_shutdown` + `overlay::shutdown_for_update`), preservação do pacote em memória caso a instalação falhe (ex.: UAC cancelado) e marcador `reopen_after_update`. |
| `report.rs` | Consolida diagnóstico, metadados e sessões e injeta JSON sanitizado (`</` → `<\/`) no template Unslop `report-template/report.html`, gravando `VONRYX_Relatorio.html`. |
| `store.rs` | Persistência atômica (`.tmp` → `rename`) de todos os arquivos JSON sob `%LOCALAPPDATA%\VONRYX\`, mantendo o tema normalizado para `"purple-orange"`. |

---

## 3. Comandos IPC (49 Tauri Commands) e Eventos

| Grupo | Comandos (`src-tauri/src/lib.rs`) |
| :--- | :--- |
| **Diagnóstico (2)** | `run_diagnosis`, `get_diagnosis` |
| **Ajustes do Windows (5)** | `list_applied_tweaks`, `apply_tweak`, `apply_all_safe_tweaks`, `revert_tweak`, `revert_all_tweaks` |
| **Otimizador por Jogo (5)** | `list_optimized_games`, `list_optimized_profiles`, `get_game_optimization`, `apply_game_optimization`, `revert_game_optimization` |
| **Biblioteca & Metadados (11)** | `list_games`, `sync_libraries`, `detect_steam_account`, `pick_game_exe`, `add_custom_game`, `remove_custom_game`, `refresh_metadata`, `search_game_metadata`, `apply_game_metadata`, `launch_game`, `install_game`, `open_game_folder` *(12)* |
| **Captura & Sessões (6)** | `capture_status`, `start_capture`, `stop_capture`, `list_sessions`, `delete_session`, `label_session` |
| **Overlay & Sensores (5)** | `overlay_runtime`, `overlay_telemetry`, `get_companion_status`, `set_overlay_preview`, `trigger_overlay_stutter` |
| **Atualizações (4)** | `get_update_status`, `check_for_updates`, `install_pending_update`, `set_update_on_game_exit` |
| **Configuração, Relatório & Suporte (10)** | `get_config`, `set_config`, `generate_report`, `save_share_card`, `open_data_folder`, `open_logs_folder`, `get_recent_logs`, `log_frontend_error`, `get_autostart`, `set_autostart` |

### Eventos Emitidos do Backend para o Frontend
- `capture-status` — Estado da captura ao vivo (ativo, jogo, PID, duração, elevado, modo anti-cheat, ad-hoc)
- `games-updated` — Atualização assíncrona da biblioteca após sincronização ou enriquecimento de metadados
- `config-updated` — Sincroniza alterações de configuração (ex.: overlay alternado via bandeja ou `Alt+Shift+O`/`P`)
- `session-saved` / `session-error` — Resultado de sessão finalizada automaticamente, manualmente ou antes de uma atualização
- `overlay-telemetry` / `overlay-config` — Telemetria ao vivo a 4 Hz (FPS, 1%/0,1% Low, frametime, sensores GPU/CPU/RAM/VRAM, API gráfica, stutter)
- `updater-status` — Estado do atualizador (`idle`, `checking`, `downloading`, `ready`, `installing`, `up_to_date`, `error`) incluindo `pct` e `install_on_game_exit`

---

## 4. Persistência Local (`%LOCALAPPDATA%\VONRYX\`)

```text
%LOCALAPPDATA%\VONRYX\
├── config.json                  # Preferências (auto_monitor, user_name, animations, overlay, metadata_sources, library_integrations)
├── last_update_check.txt        # Timestamp epoch/ISO da última verificação automática (polling 15 min)
├── reopen_after_update          # Marcador temporário consumido no boot pós-atualização para abrir visível
├── diagnosis.json               # Último diagnóstico do PC (hardware + checks + score)
├── custom_games.json            # Jogos adicionados manualmente
├── metadata_cache.json          # Cache local de capas, banners, gêneros, estúdio, ano e uploads manuais
├── tweaks_backup.json           # Backup imutável dos ajustes do Windows
├── game_backups\<game_id>\      # Backup byte-a-byte + metadados do perfil aplicado por jogo
├── sessions\<session_id>.json   # Histórico completo de sessões com métricas in-game e timeline
├── captures\                    # CSVs temporários do PresentMon (limpos após processamento)
├── cards\                       # Cards PNG 1200×675 compartilháveis
├── logs\vonryx.log              # Logs locais rotativos (até 3×2 MB)
└── reports\VONRYX_Relatorio.html # Relatório de desempenho HTML/PDF (padrão Unslop)
```

---

## 5. Segurança, Anti-Cheat e Qualidade

1. **Zero injeção de DLL:** PresentMon ETW, PDH, sensores ADL2/NVML, leitura passiva Afterburner/RTSS e overlay click-through operam 100% fora do processo do jogo.
2. **Zero PowerShell (`PowerShell spawns: 0`):** toda elevação sob demanda usa `ShellExecuteExW("runas")` diretamente, evitando falsos positivos heurísticos no Windows Defender.
3. **Leitura segura de bancos locais:** `sqlite_ro.rs` (GOG Galaxy) e o leitor LiteDB v4 (Playnite) abrem bancos de terceiros exclusivamente em modo somente leitura, sem nunca travar ou escrever nos arquivos das lojas.
4. **Atualizações verificadas (Ed25519) com recuperação de erro:** chave pública embutida em `tauri.conf.json`; se `update.install(&bytes)` falhar (ex.: UAC cancelado), o pacote permanece em memória e o monitor é retomado automaticamente (`resume_monitor`).
5. **Suíte de testes automatizados:** **59 testes unitários Rust** cobrindo métricas, captura, overlay, otimizador (12 parsers), integrações de lojas (Epic/Playnite/merge), sensores, diagnóstico, tweaks, elevação Win32, single-instance, relatório e atualizador.
