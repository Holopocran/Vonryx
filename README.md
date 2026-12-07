# VONRYX

> **Biblioteca de jogos unificada, diagnóstico de PC, telemetria real de FPS in-game, overlay anti-cheat safe (6 estilos), otimizador 1-clique (Windows + 100% dos jogos), atualizações automáticas inteligentes e relatório de desempenho em HTML/PDF.**

Versão atual: **`v0.3.2` (`0.3.2-27`)** · Plataforma: **Windows 10/11 (x64)** · Stack: **Tauri 2 (Rust 2024) + React 19 + TypeScript + Vite 8 + Intel PresentMon 2.6.0**

<p align="center">
  <img src="docs/design-lab/icones/04-roxo-laranja/master-1024.png" alt="Ícone Oficial VONRYX — Obsidian Monolith #04 (Roxo & Laranja)" width="160" />
</p>

---

## Principais Funcionalidades

### 1. Biblioteca de Jogos estilo Playnite & Integrações de 13 Lojas PC
- **Detecção automática de jogos instalados e não instalados** via **Ajustes → Integrações de jogos**:
  - **Steam** (`libraryfolders.vdf`, `appinfo.vdf` v39/v40/v41, `localconfig.vdf`, `librarycache` + SteamID64 / Steam Web API opcional)
  - **Epic Games** (manifests instalados + `catcache.bin` Base64 JSON com capas e banners nativos)
  - **GOG Galaxy** (leitura nativa somente leitura de `galaxy-2.0.db` via `winsqlite3.dll`, zero dependências externas)
  - **Playnite** (leitor próprio em Rust de LiteDB v4 BSON para `games.db`, `genres.db` e `companies.db`)
  - **EA app**, **Ubisoft Connect**, **Xbox / Microsoft Store**, **Battle.net**, **Riot Games**, **Amazon Games**, **itch.io**, **Rockstar Games Launcher** e **Minecraft Java Edition** (**SKlauncher**, Prism, Modrinth, TLauncher e Oficial), além de **jogos manuais** via seletor nativo `.exe` (`GetOpenFileNameW`).
- **Filtros, organização e visual adaptável a qualquer monitor:**
  - Abas rápidas (*Instalados* por padrão, *Todos*, *Não instalados*, *Otimizados* e *Favoritos*), busca por nome/estúdio/gênero, painel expansível multi-seleção por loja/gênero/status, ordenação, agrupamento, favoritos/ocultos e **Presets de filtro salvos**.
  - Seletor de tamanho dos cards (**`P` / `M` / `G`**), alternância **Grade / Lista** (2 colunas em telas ultrawide), preenchimento fluido para monitores **16:9, 16:10, 21:9 ultrawide e 32:9**, ano de lançamento padronizado na capa e carregamento progressivo (`IntersectionObserver`) para bibliotecas com 1.000+ jogos.
- **6 fontes de metadados + upload manual:** **Steam Store**, **Xbox / Microsoft Store**, **GOG Catalog**, **LaunchBox GamesDB**, **CheapShark** + chaves opcionais **SteamGridDB** e **RAWG.io**, botão único **Atualizar** (preenche apenas o que falta) e envio manual de capa/banner (`PNG`, `JPG`, `WebP`, `GIF`).
- **Jogar, Jogar e medir e Instalar em 1 clique:** ao iniciar um jogo pelo app, o VONRYX recolhe para a bandeja do sistema e reabre automaticamente ao encerrar a partida já exibindo a nova sessão; jogos não instalados oferecem botão **Instalar** em 1 clique no launcher correspondente.

### 2. Otimizador por Jogo em 1 Clique (100% dos Jogos + Recomendação Personalizada)
- **Melhor opção automática na primeira abertura:** analisa o perfil/gêneros do jogo, sua GPU/VRAM, a taxa em Hz do monitor e sessões anteriores para pré-selecionar a melhor opção (**Qualidade**, **Equilibrado** ou **Máximo FPS**), posicionar o destaque `★` e explicar o motivo no seu PC.
- **24 perfis dedicados + detector genérico Unreal Engine + Otimizador Universal Windows/Runtime para 100% dos jogos:**
  - *Counter-Strike 2*, *Valorant*, *Fortnite*, *Cyberpunk 2077*, *Red Dead Redemption 2*, *Elden Ring*, *Call of Duty / Warzone*, *Grand Theft Auto V / Enhanced*, *Battlefield 6* e *Battlefield 4*, *Delta Force* (`UserSystemSettingHD.ini`), *Assassin's Creed Origins / Mirage / Black Flag*, *Diablo IV*, *The Witcher 3*, *Ghost Recon Wildlands / Breakpoint*, *The Division / The Division 2*, *Crimson Desert*, *Rise of the Tomb Raider*, *Zelda on PC* (`settings.ini`) e *Minecraft Java Edition* (`options.txt`).
  - Qualquer jogo sem arquivo dedicado (inclusive jogos manuais) recebe otimizações Windows + Runtime (GPU de Alto Desempenho, Flip Model/VRR, DPI nativo, prioridade de CPU, timer de 1 ms e energia durante a partida).
- **Segurança total:** exibe o diff exato (`Atual → Novo`), preserva o perfil aplicado visível nos cards/lista/detalhes, bloqueia alterações com o jogo aberto, grava **backup imutável byte-a-byte** e reverte em 1 clique. Fluxo automático **`Antes → Depois · <Perfil>`**.

### 3. Diagnóstico Raio-X do PC & Otimizador Seguro do Windows
- Inventário nativo via WMI, Registro e `cfgmgr32.dll` (leitura real de **Resizable BAR / AMD SAM** via `ResType_MemLarge` e distinção correta de discos USB vs. internos), gerando nota **0–100**.
- **5 ajustes seguros do Windows em 1 clique** (individual ou **Otimizar Windows**) com backup imutável e **Restaurar / Restaurar tudo**: Plano de Energia, Modo de Jogo, Xbox Game DVR, HAGS (com aviso de reinício) e Taxa de atualização máxima nativa do monitor (`EnumDisplaySettingsW` + `CDS_TEST` + `ChangeDisplaySettingsW`).

### 4. Telemetria Real (PresentMon 2.6.0) + FPS In-Game + Fallback Anti-Cheat
- Sessão ETW standby iniciada desde o boot em modo elevado (captura FPS real mesmo em jogos com anti-cheat rigoroso como *Battlefield 6*), zero injeção de DLL, `--no_track_input --set_circular_buffer_size 32768`, janela de 2000 frames calibrada para monitores **144 / 200 / 240 / 360+ Hz** e suporte a **Minecraft Java (`javaw.exe`)** ignorando launchers.
- **Zero PowerShell (`PowerShell spawns: 0`):** elevação 100% nativa via Win32 `ShellExecuteExW("runas")` (`win_elevate.rs` + `--capture-relay`), eliminando alertas de falso positivo no Windows Defender.
- **Filtro automático `in-game`:** descarta telas de loading e picos de menu 2D para exibir **FPS médio, mínimo e máximo in-game**; gráfico SVG responsivo (`ResizeObserver` + `getScreenCTM`) com mira alinhada ao cursor em qualquer largura de monitor e alternância **`in-game` / `Sessão completa`**.
- **Coletor paralelo nativo (AMD ADL2 / NVIDIA NVML / PDH `PdhAddEnglishCounterW` / `sysinfo`):** registra uso real de GPU %, temperatura, clock, watts, ventoinha, CPU %, RAM e VRAM, assumindo automaticamente como fallback em jogos onde anti-cheat bloqueia frames.

### 5. Overlay In-Game Click-Through (6 Estilos + Pro Telemetry)
- Janela transparente click-through ultraleve sem `backdrop-filter` nem animações contínuas a 200 Hz (zero interferência em `Independent Flip` DX12/Vulkan), criação lazy e exibição somente quando o jogo em captura está em primeiro plano (`GetForegroundWindow`).
- **6 estilos selecionáveis** (`01 · Laser Pill`, `02 · Telemetry Strip`, `03 · Cockpit Card`, `04 · Stealth Floating`, `05 · Dynamic Pulse Dock` e **`06 · Pro Telemetry`** estilo Afterburner/RTSS), tamanho `80%–130%`, seletor de métricas, 4 cantos, opacidade e leitura nativa automática via Shared Memory do **MSI Afterburner** e **RTSS** (sem injetar OSD fantasma no RTSS).
- Atalhos globais Win32 (`RegisterHotKey`): `Alt + Shift + O` (ligar/desligar captando o jogo em foco) e `Alt + Shift + P` (alternar estilo).

### 6. Relatório de Desempenho (Unslop + PDF) & Card PNG Compartilhável
- **Gerar minha página** exporta `%LOCALAPPDATA%\VONRYX\reports\VONRYX_Relatorio.html` no mesmo sistema **grafite fosco** do app (`Inter` + `JetBrains Mono` tabular, sem partículas ou glows), com Score Ring, painel **Setup e saúde do PC**, gráficos de FPS de 256 px com mira interativa, placar comparativo tabular e botão **Salvar PDF** (`@media print`).
- **Compartilhar card** gera um **card PNG 1200×675** (hardware, FPS in-game, 1% low, frametime, gráfico e delta `Antes → Depois`), copia direto para a área de transferência e salva em `%LOCALAPPDATA%\VONRYX\cards\`.

### 7. Atualizações Automáticas Inteligentes (Assinatura Ed25519)
- Verifica novas releases no boot (5 s), a cada **15 minutos** em segundo plano e após o fim de partidas (nunca durante o jogo), baixa e valida a assinatura **Ed25519** silenciosamente e avisa no banner, na barra superior e na bandeja do sistema — o usuário apenas aceita para instalar e reiniciar.
- Durante uma captura ativa, oferece **Parar monitoramento e reiniciar** (salva a sessão com segurança, limpa RTSS/overlay, encerra o PresentMon standby sem locks e aplica o NSIS silencioso) ou **Ao fechar o jogo** (aplica automaticamente assim que a partida terminar). Caso o UAC seja cancelado, a atualização permanece pronta em memória para tentar novamente sem rebaixar.

---

## Identidade Visual (Unslop · Grafite Fosco)

- **Identidade única oficial — Roxo & Laranja sobre grafite fosco:** superfícies neutras (`#0f0f10` / `#141415` / `#19191b` / `#232325`) com bordas hairline (`8%`), destaque primário **Roxo `#a855f7`** (botões primários `#9333ea` com contraste AA) e telemetria secundária **Laranja `#ff7a18`**.
- **Tipografia:** **Inter** (400/500/600, *sentence case*), **JetBrains Mono** (`tabular-nums` para métricas) e **Chakra Petch** exclusivamente na marca `VONRYX`. Ícones lineares SVG `16 px` (`stroke-width: 1.5`), grade de espaçamento `4 px` e ícone oficial **#04 Obsidian Monolith** ([MonolithMark.tsx](src/MonolithMark.tsx)).

---

## Estrutura do Projeto (`C:\Dev\VONRYX`)

```text
C:\Dev\VONRYX
├── .github/workflows/release.yml      # CI/CD de release assinada (tags v*.*.*, NSIS + latest.json)
├── CHANGELOG.md                       # Histórico detalhado de versões (extraído nas releases)
├── README.md                          # Este arquivo
├── SECURITY.md                        # Política de segurança, privacidade e assinatura de código
├── docs/
│   ├── index.html                     # Site oficial (GitHub Pages) no padrão Unslop
│   ├── mapa.html                      # Mapa interativo do app com interface fiel ao VONRYX
│   ├── releases.html                  # Página de downloads oficiais (API GitHub Releases)
│   ├── changelog.html                 # Linha do tempo filtrável de mudanças
│   ├── seguranca.html                 # Privacidade local, anti-cheat e assinatura de código
│   ├── site.css                       # Design system compartilhado do site (grafite fosco)
│   ├── ARQUITETURA.md                 # Arquitetura técnica (21 módulos Rust, 49 comandos IPC)
│   ├── HISTORICO_E_DECISOES.md        # Registro completo v0.1.0 → v0.3.2-20 e decisões técnicas
│   └── design-lab/                    # Arquivo histórico de ícones, overlays e Brand Kit
├── public/
│   ├── favicon.svg                    # Favicon Monolith V (roxo/laranja)
│   └── fonts/                         # Fontes locais (Chakra Petch, Inter, JetBrains Mono)
├── report-template/
│   └── report.html                    # Template do Relatório de Desempenho (Unslop + PDF)
├── src/                               # Frontend React 19 + TypeScript (Vite 8)
│   ├── App.tsx                        # Janela principal (Jogos, Painel, Diagnóstico, Sessões, Ajustes)
│   ├── App.css                        # Matte Graphite Instrument System (4 px grid, P/M/G, ultrawide)
│   ├── OverlayApp.tsx                 # Janela do Overlay in-game (6 estilos + Pro Telemetry)
│   ├── overlay.css                    # Estilos click-through sem blur/ghosting
│   ├── MonolithMark.tsx               # SVG Monolith V, SplashScreen e loader 2B Border-Beam
│   ├── shareCard.ts                   # Gerador Canvas 1200×675 de Card PNG compartilhável
│   ├── api.ts                         # Tipagens e wrappers dos 49 comandos IPC
│   ├── fonts.css                      # Declarações @font-face locais
│   └── main.tsx                       # Roteador entre janela principal e janela overlay
└── src-tauri/                         # Backend nativo Rust 2024 (Tauri 2 — 21 módulos)
    ├── Cargo.toml                     # 10 crates diretos (zero bloat)
    ├── tauri.conf.json                # Janela frameless, CSP, updater Ed25519 e NSIS perMachine
    ├── binaries/                      # Intel PresentMon 2.6.0 + licença MIT
    ├── icons/                         # Ícones oficiais (ICO DIB32, ICNS, PNG, Appx)
    ├── nsis/hooks.nsh                 # Hooks NSIS (atalho Menu Iniciar + tarefa agendada elevada)
    └── src/                           # 21 módulos nativos (ver docs/ARQUITETURA.md)
```

---

## Como Desenvolver, Testar e Compilar

### Pré-requisitos
- **Node.js 22+** e **pnpm 10+**
- **Rust (`rustc` / `cargo` edition 2024)** + MSVC Build Tools
- **Windows 10/11 x64** com WebView2 Runtime

### Comandos (PowerShell)
```powershell
# Instalar dependências do frontend
pnpm install

# Desenvolvimento (hot reload frontend + backend Rust)
pnpm tauri dev

# Checagem TypeScript + build de produção do frontend
pnpm build

# Rodar todos os testes unitários Rust (59 testes)
cargo test --manifest-path src-tauri\Cargo.toml

# Compilar executável final + instalador NSIS (x64) + assinatura .sig
$env:TAURI_SIGNING_PRIVATE_KEY = "$env:USERPROFILE\.tauri\vonryx.key"
pnpm tauri build
```

---

## Documentação e Páginas Web
- [**Site Oficial (GitHub Pages)**](docs/index.html) (`https://holopocran.github.io/Vonryx/`)
- [**Mapa Interativo do App**](docs/mapa.html) (`https://holopocran.github.io/Vonryx/mapa.html`)
- [**Releases / Downloads**](docs/releases.html) · [**Changelog Web**](docs/changelog.html) · [**Privacidade & Segurança Web**](docs/seguranca.html)
- [**Changelog Markdown**](CHANGELOG.md)
- [**Arquitetura Técnica Completa**](docs/ARQUITETURA.md)
- [**Histórico Consolidado e Decisões**](docs/HISTORICO_E_DECISOES.md)
- [**Política de Segurança e Assinatura**](SECURITY.md)

---

## Licença & Privacidade
- Distribuído sob a licença [**MIT**](LICENSE) (código aberto, aprovado pela OSI). Inclui [Intel PresentMon](src-tauri/binaries/PRESENTMON_LICENSE.txt) (licença MIT).
- Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/). Consulte [SECURITY.md](SECURITY.md).
- **Zero telemetria externa:** todos os diagnósticos, backups e sessões ficam 100% locais em `%LOCALAPPDATA%\VONRYX\`.
