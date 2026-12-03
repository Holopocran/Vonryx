# VONRYX

> **Diagnóstico de PC, Telemetria de FPS In-Game, Overlay Anti-Cheat Safe, Otimizador 1-Clique (Windows + Jogos), Auto-Update Assinado e Gerador de Showcase Interativo.**

Versão atual: **`v0.3 · Build 1` (`0.3.1`)** · Plataforma: **Windows 10/11 (x64)** · Stack: **Tauri 2 (Rust 2024) + React 19 + TypeScript + Vite 8 + Intel PresentMon 2.6.0**

<p align="center">
  <img src="docs/design-lab/icones/04-roxo-laranja/master-1024.png" alt="Ícone Oficial VONRYX — Obsidian Monolith #04 (Roxo & Laranja)" width="180" />
</p>

---

## Principais Funcionalidades

### 1. Biblioteca de Jogos & Metadados Nativos
- Detecção automática em **8 launchers**: **Steam**, **Epic Games**, **Ubisoft Connect**, **GOG Galaxy**, **Rockstar Games Launcher**, **Xbox App**, **EA app** e **Battle.net**, além de **jogos manuais** com seletor nativo de `.exe` do Windows (`GetOpenFileNameW`).
- Download nativo de **capas verticais, banners widescreen (`hero_url`), gêneros, estúdio e ano** via `winhttp.dll` (Steam `IStoreBrowseService` + `appdetails` + `storesearch` + GOG v2 API), com cache local persistente (`metadata_cache.json`). Funciona nativamente em qualquer PC sem depender de servidor externo.
- Alternância entre visualização **Cards** e **Lista** com animação suave (View Transitions API), desativável em **Ajustes**, além de navegação pelos botões **Voltar/Avançar do mouse** (`XBUTTON1`/`XBUTTON2`) e `Alt + Setas`.
- **Abrir jogo direto pelo VONRYX:** dentro dos detalhes de cada jogo, dois botões explícitos — **Jogar** (abre normalmente sem medir) e **Jogar e medir** (abre já ativando telemetria e overlay, ou anexa imediatamente se o jogo já estiver rodando).

### 2. Otimizador por Jogo em 1 Clique (Hardware-Aware + Backup & Reverter)
- Ao abrir qualquer jogo na aba **Jogos**, o VONRYX lê os arquivos reais de configuração do jogo e calcula 3 perfis adaptados ao hardware do PC (GPU dedicada vs. integrada/iGPU, VRAM, threads de CPU e taxa máxima em Hz do monitor): **Qualidade**, **Recomendado ★** e **Máximo FPS**.
- **Detecção automática de iGPU / pouca VRAM (`< 5,5 GB`):** desativa recursos incompatíveis (como Frame Generation / Anti-Lag em GPUs Intel UHD), ajusta corretamente enums oficiais de upscaling (FSR 2 / XeSS / DLSS) e sugere escala de resolução (**720p / 900p**) quando o hardware ou a telemetria real (`< 35 FPS`) exigem alívio de carga.
- **21 perfis dedicados + detector genérico Unreal Engine (`GameUserSettings.ini`)**:
  - *Counter-Strike 2* (`cs2_video.txt`), *Valorant* (`GameUserSettings.ini`), *Fortnite* (`GameUserSettings.ini`)
  - *Cyberpunk 2077* (`UserSettings.json`), *Red Dead Redemption 2* (`system.xml`), *Elden Ring* (`GraphicsConfig.xml`)
  - *Call of Duty / Warzone* (`options.4.cod24.cst` / `cod23` / `cod22`)
  - *Grand Theft Auto V / Enhanced* (`settings.xml`)
  - *Battlefield 6* (`PROFSAVE_profile` + `user.cfg` com threads Frostbite) e *Battlefield 4* (`PROFSAVE_profile`)
  - *Assassin's Creed Origins* (`ACO.ini`), *Mirage* (`ACMirage.ini`) e *Black Flag / Resynced* (`Assassin4.ini`)
  - *Diablo IV* (`LocalPrefs.txt`), *The Witcher 3: Wild Hunt* (`dx12user.settings` / `user.settings`)
  - *Ghost Recon Wildlands* (`GRW.ini`) e *Breakpoint* (`GRB.ini`)
  - *Tom Clancy's The Division* e *The Division 2* (`graphic settings.cfg`)
  - *Crimson Desert* (`user_engine_option_save.xml`) e *Rise of the Tomb Raider* (`HKCU\Software\Crystal Dynamics\...\Graphics`)
  - Qualquer jogo Unreal Engine com `GameUserSettings.ini` (ex.: *Minecraft Dungeons*)
- **Fluxo automático `Antes → Otimizar → Depois`:** ao aplicar um perfil, a última sessão sem rótulo é marcada automaticamente como `Antes` e a próxima sessão medida recebe automaticamente `Depois · <Perfil>`.
- Exibe o **diff exato (`Valor atual → Novo valor` + motivo)** antes de aplicar, bloqueia se o jogo estiver aberto, cria **backup imutável byte-a-byte** do original e oferece botão **Reverter original**.
- Para jogos sem perfil de arquivo mapeado, gera **recomendações inteligentes baseadas na telemetria real** daquele jogo.

### 3. Diagnóstico Raio-X do PC & Otimização Segura do Windows (1 Clique)
- Inventário completo via WMI, Registro e `cfgmgr32.dll` (incluindo detecção real de **Resizable BAR / AMD SAM** pelo intervalo PCIe `ResType_MemLarge` e distinção correta de discos USB vs. HDD interno), gerando nota de **0 a 100**.
- **5 ajustes seguros do Windows aplicáveis em 1 clique** (individual ou **Otimizar Windows**) com **backup automático** e **Reverter / Reverter tudo**:
  1. **Plano de energia** (`Alto desempenho`, com fallback para `Equilibrado`)
  2. **Modo de Jogo do Windows**
  3. **Gravação em segundo plano do Xbox Game Bar (Game DVR)**
  4. **Agendamento de GPU acelerado por hardware (HAGS)** *(com aviso de reinicialização)*
  5. **Taxa de atualização máxima nativa do monitor** via `user32.dll` (`EnumDisplaySettingsW` + validação `CDS_TEST` + `ChangeDisplaySettingsW`)
- Itens de **BIOS (XMP/DOCP/EXPO, ReBAR/SAM)**, **hardware** e **segurança (VBS/HVCI)** permanecem somente guiados passo a passo.

### 4. Telemetria Real (PresentMon 2.6.0) + FPS In-Game Real + Fallback Anti-Cheat
- Captura **automática em segundo plano** ao abrir jogos (quando elevado / instalado via setup) ou iniciada pelo botão **Jogar e medir** (funciona com FPS ao vivo no overlay tanto elevado quanto no modo standalone sem Admin, via relay compartilhado sem lock exclusivo).
- Usa **Intel PresentMon 2.6.0** via ETW do Windows (zero injeção de DLL), com flags `--no_track_input --set_circular_buffer_size 16384` (imune a perda de frames com mouses 1000–8000 Hz).
- **Filtro automático de FPS In-Game:** calcula a mediana da sessão e descarta picos irreais de telas de carregamento e menus 2D, exibindo **FPS médio in-game**, **FPS mínimo in-game** e **FPS máximo in-game** — com botão no gráfico para alternar entre **Só in-game (sem menus)** e **Sessão completa**.
- Coletor paralelo nativo via **PDH (`PdhAddEnglishCounterW`, independente do idioma do Windows) + `sysinfo`**:
  - Em jogos normais: enriquece a sessão com **CPU %** e **pico de VRAM (GB)** reais.
  - Em jogos com anti-cheat que bloqueiam frames do PresentMon (ex.: *Battlefield 6*): assume automaticamente como **fallback anti-cheat**, registrando **GPU %, CPU %, pico de VRAM e linha do tempo** sem perder a sessão.

### 5. Overlay In-Game Transparente (5 Estilos + Anti-Cheat Safe)
- Janela transparente **click-through** (`WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE`), criação **lazy**, renderização limpa sem rastro/fantasma no WebView2 transparente e visibilidade inteligente apenas quando o jogo está em foco (`GetForegroundWindow`).
- **5 estilos selecionáveis em Ajustes** (ou ao vivo no jogo):
  - `01 · Laser Pill` · `02 · Telemetry Strip` · `03 · Cockpit Card` · `04 · Stealth Floating` · `05 · Dynamic Pulse Dock` (alerta automático de stutter)
- **Atalhos globais nativos Win32 (`RegisterHotKey`):**
  - `Alt + Shift + O` — Mostrar / esconder overlay
  - `Alt + Shift + P` — Alternar entre os 5 estilos
- Opacidade e posição nos 4 cantos configuráveis + modo **Prévia ao vivo** e **Simular stutter** nos Ajustes.

### 6. Página Showcase Interativa & Card PNG Compartilhável (1 Clique)
- Botão **Compartilhar card** dentro de qualquer jogo gera um **card PNG 1200×675** no tema ativo (hardware, FPS in-game, 1% Low, Mín–Máx, frametime, gráfico neon e delta `Antes → Depois`), copia direto para a área de transferência (`Ctrl+V` no WhatsApp/Discord) e salva em `%LOCALAPPDATA%\VONRYX\cards\`.
- Botão **Gerar minha página** gera `%LOCALAPPDATA%\VONRYX\reports\VONRYX_Relatorio.html` respeitando o **tema ativo no app** (**Roxo & Laranja** oficial ou **Vermelho & Ciano** clássico) e as métricas de **FPS in-game**:
  - Hero com partículas, 4 KPIs e carrossel de jogos;
  - Barra fixa com menu retrátil `Jogos ▾` por gênero;
  - **Capítulo 01 · Infra & BIOS** em palco orbital 3D;
  - Capítulos individuais por jogo com banner, gráfico SVG animado de linha do tempo e comparador interativo de sessões;
  - **Placar Geral** filtrável/ordenável + **Ficha da Máquina**.

### 7. Atualizações Automáticas com Assinatura Ed25519
- Integração nativa com **`tauri-plugin-updater`** apontando para **GitHub Releases** (`latest.json`) com verificação criptográfica **Ed25519**.
- Checa silenciosamente em segundo plano (**máx. 1 vez a cada 6 horas**, nunca durante jogos), baixa, valida a assinatura Ed25519 e **aplica automaticamente** (`installMode: "quiet"`) reiniciando o VONRYX sozinho — ou aguarda o fim da captura se houver jogo aberto.
- Pipeline automatizado em [`.github/workflows/release.yml`](.github/workflows/release.yml): só dispara em tags semver (`v*.*.*`), extrai as notas automaticamente do [`CHANGELOG.md`](CHANGELOG.md), compila/assina o instalador NSIS e publica como rascunho.

---

## Identidade Visual

- **Tema oficial (`★ Oficial`):** Fundo Violeta-Obsidiana (`#07050C` / `#0E0B16` / `#141022` / `#1C1630`), Roxo Ultravioleta primário (`#A855F7` / `#C084FC`) e Laranja Solar secundário (`#FF7A18` / `#FF9842`).
- **Tema alternativo (`Clássico`):** Vermelho Carmesim (`#FF2D55`) & Ciano Elétrico (`#22D3EE`), selecionável em **Ajustes → Tema do aplicativo** (aplicado ao app, splash, overlay e Showcase HTML).
- **Ícone oficial:** **#04 Obsidian Monolith** (versão Roxo & Laranja) com ignição animada do núcleo V, loader **2B Border-Beam** e splash screen de entrada ([MonolithMark.tsx](src/MonolithMark.tsx)).
- **Arquivo visual completo:** [docs/design-lab/index.html](docs/design-lab/index.html) e [docs/design-lab/comparativo-icones.md](docs/design-lab/comparativo-icones.md).

---

## Estrutura do Projeto (`C:\Dev\VONRYX`)

```text
C:\Dev\VONRYX
├── .github/workflows/release.yml      # CI/CD de release assinada (tags v*.*.*, NSIS + latest.json)
├── CHANGELOG.md                       # Histórico de versões (extraído automaticamente nas releases)
├── README.md                          # Este arquivo
├── docs/
│   ├── index.html                     # Landing Page oficial (GitHub Pages) com download dinâmico e temas duais
│   ├── ARQUITETURA.md                 # Arquitetura técnica, comandos Tauri, IPC e storage
│   ├── HISTORICO_E_DECISOES.md        # Registro completo das versões, bugs resolvidos e roadmap
│   └── design-lab/                    # Comparadores HTML de ícones, animações, overlays e Brand Kit Animado
├── public/
│   ├── favicon.svg                    # Favicon Monolith V (roxo/laranja)
│   └── fonts/                         # Fontes locais (Chakra Petch, Inter, JetBrains Mono)
├── report-template/
│   └── report.html                    # Template completo do Showcase HTML embutido no binário
├── src/                               # Frontend React + TypeScript (Vite)
│   ├── App.tsx                        # Janela principal (Jogos, Painel, Diagnóstico, Sessões, Ajustes)
│   ├── App.css                        # Temas Roxo/Laranja (oficial) + Vermelho/Ciano, animações e banner de update
│   ├── shareCard.ts                   # Gerador Canvas 1200×675 do Card PNG compartilhável (Clipboard + disco)
│   ├── OverlayApp.tsx                 # Janela do Overlay in-game (5 estilos + stutter alert)
│   ├── overlay.css                    # Estilos do Overlay click-through
│   ├── MonolithMark.tsx               # Ícone SVG Monolith V, SplashScreen e loader 2B Border-Beam
│   ├── api.ts                         # Tipagens e wrappers tipados dos 36 comandos Tauri
│   ├── fonts.css                      # Declarações @font-face locais
│   └── main.tsx                       # Roteador entre janela principal e janela overlay
└── src-tauri/                         # Backend nativo Rust (Tauri 2)
    ├── Cargo.toml                     # Dependências enxutas (10 crates)
    ├── tauri.conf.json                # Configuração de janela, CSP, ícones, updater Ed25519 e bundle NSIS
    ├── binaries/                      # Intel PresentMon 2.6.0 + licença MIT
    ├── icons/                         # Pacote completo de ícones (ICO, ICNS, PNG, Appx, master 1024px)
    ├── nsis/hooks.nsh                 # Hooks de instalação (tarefa agendada elevada) e desinstalação
    └── src/
        ├── lib.rs                     # Bootstrap Tauri, janela adaptativa, bandeja e 36 comandos
        ├── diagnostics.rs             # WMI, Registro e detecção real de ReBAR/SAM (cfgmgr32.dll)
        ├── tweaks.rs                  # 5 ajustes seguros do Windows + backup/reversão
        ├── games.rs                   # Detecção em 8 launchers + jogos manuais + inicialização nativa
        ├── metadata.rs                # Capas/banners/gêneros/estúdio/ano nativos (winhttp.dll)
        ├── game_optimizer.rs          # Otimizador 1-clique hardware-aware (21 perfis + Unreal + Antes/Depois) + backup
        ├── capture.rs                 # Monitoramento automático/manual + PresentMon stdout live + relay compartilhado
        ├── metrics.rs                 # Parser CSV PresentMon v1/v2, FPS in-game (médio/mín/máx), 1%/0,1% Low e stutters
        ├── telemetry.rs               # Coletor PDH (GPU 3D %, VRAM GB) + CPU % (fallback anti-cheat)
        ├── overlay.rs                 # Janela Win32 click-through, GetForegroundWindow e RegisterHotKey
        ├── updater.rs                 # Auto-update silencioso Ed25519 (cooldown 6h, download + restart seguro)
        ├── report.rs                  # Injeção de dados no Showcase HTML autônomo
        ├── single_instance.rs         # Named Event cross-elevation com SDDL (sem travar WebView2)
        └── store.rs                   # Persistência atômica em %LOCALAPPDATA%\VONRYX
```

---

## Como Desenvolver, Testar e Compilar

### Pré-requisitos
- **Node.js 22+** e **pnpm**
- **Rust (`rustc` / `cargo` 1.95+ / edition 2024)** + MSVC Build Tools
- **Windows 10/11 x64** com WebView2 Runtime

### Comandos
```powershell
# Instalar dependências do frontend
pnpm install

# Desenvolvimento (hot reload frontend + backend Rust)
pnpm tauri dev

# Checagem TypeScript + build de produção do frontend
pnpm build

# Rodar os testes unitários Rust (31 testes)
cd src-tauri
cargo test

# Compilar executável standalone rápido (sem empacotar NSIS)
cd ..
pnpm tauri build --no-bundle

# Compilar executável final + instalador NSIS (x64) + assinatura .sig
$env:TAURI_SIGNING_PRIVATE_KEY = "$env:USERPROFILE\.tauri\vonryx.key"
pnpm tauri build
```

### Artefatos Gerados
- **Executável standalone:** `src-tauri\target\release\vonryx.exe` (~8,2 MB)
- **Instalador Windows (NSIS, Português BR):** `src-tauri\target\release\bundle\nsis\VONRYX_0.3.0_x64-setup.exe` (~3,4 MB)
- **Assinatura Ed25519 (updater):** `src-tauri\target\release\bundle\nsis\VONRYX_0.3.0_x64-setup.exe.sig`

---

## Documentação Adicional
- [**Landing Page Oficial (GitHub Pages)**](docs/index.html) (`https://holopocran.github.io/Vonryx/`)
- [**Changelog (v0.3.0 / v0.2.2 / v0.2.1 / v0.2.0 / v0.1.0)**](CHANGELOG.md)
- [**Arquitetura Técnica Completa**](docs/ARQUITETURA.md)
- [**Histórico Consolidado, Decisões e Roadmap**](docs/HISTORICO_E_DECISOES.md)
- [**Design Lab (Ícones, Animações, Overlays e Brand Kit)**](docs/design-lab/index.html)
- [**Brand Kit Visual, Tiny Workers & Motion-Freeze**](docs/design-lab/brand-kit.html)
- [**Segurança, Privacidade & Política de Assinatura**](SECURITY.md)

---

## Download & Assinatura de Código
- Baixe a versão mais recente para Windows 10/11 (x64) em [**GitHub Releases**](https://github.com/Holopocran/Vonryx/releases/latest).
- Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/). Consulte nossa política completa em [SECURITY.md](SECURITY.md).

---

## Licença & Privacidade
- Distribuído sob a licença [**MIT**](LICENSE) (código aberto, aprovado pela OSI). Inclui [Intel PresentMon](src-tauri/binaries/PRESENTMON_LICENSE.txt) (licença MIT).
- **Zero telemetria externa:** todos os diagnósticos, backups e sessões ficam 100% locais em `%LOCALAPPDATA%\VONRYX\`. Consulte [SECURITY.md](SECURITY.md) para detalhes da política de privacidade e assinatura de código.
