# VONRYX — Histórico Consolidado, Decisões e Encerramento

Este documento consolida **todo o trabalho realizado durante a criação e evolução do VONRYX (`v0.1.0` → `v0.3.0`)**, incluindo a origem do projeto, cada pedido do usuário, decisões técnicas, correções de bugs reais em campo, distribuição/assinatura e identidade visual.

---

## 1. Origem do Projeto

O VONRYX nasceu a partir de uma maratona real de diagnóstico, correção de estabilidade e benchmarks em jogos realizada no PC de testes (**AMD Ryzen 7 5700X3D · AMD Radeon RX 9070 XT 16 GB · 32 GB DDR4 @ 3133 MT/s · ASUS ROG STRIX B550-F GAMING WIFI II · Monitor 2560×1080 @ 200 Hz · Windows 11 Pro build 26300**), (`Showcase_Otimizacao_PC_ROG.html` / `build_web.py`).

A partir desse protótipo web, o projeto foi estruturado como um aplicativo desktop nativo para qualquer PC em **`C:\Dev\VONRYX`**.

---

## 2. Entregas do Editor 1 — Core, Otimização, Telemetria e Showcase

| Fase | Pedido / Objetivo | O que foi implementado |
| :--- | :--- | :--- |
| **MVP Base** | Criar app leve nativo Windows + instalador | Projeto Tauri 2 + Rust + React/TS em `C:\Dev\VONRYX`, PresentMon 2.6.0 embutido, instalador NSIS (`perMachine`, PT-BR) com tarefa agendada elevada (`hooks.nsh`). |
| **Diagnóstico Real** | Detectar gargalos reais de hardware e Windows | WMI + Registro + leitura real de **Resizable BAR / AMD SAM** via `cfgmgr32.dll` (`16384 MB` confirmados na RX 9070 XT) + classificação correta de HDs externos USB (`BusType == 7`) para evitar falso positivo. |
| **Biblioteca & Metadados** | Detectar todos os jogos e baixar capas/metadados nativamente em qualquer PC | Scanner de 8 launchers + jogos manuais com seletor nativo `.exe` (`GetOpenFileNameW`, incluindo *Crimson Desert* e *AC Black Flag Resynced*). Enriquecimento via `winhttp.dll` (Steam `IStoreBrowseService` + `appdetails` + `storesearch` + GOG v2) com cache local `metadata_cache.json`. |
| **UX & Navegação** | Jogos em primeiro plano, animações suaves desativáveis, tamanho Ultrawide e botão Voltar do mouse | Aba **Jogos** como tela inicial; janela adaptativa `1460×780` em ultrawide (`aspect >= 2.0`) e `1240×780` em 16:9; View Transitions entre Cards/Lista com opção **Animações da interface** em Ajustes; tela completa de métricas ao clicar no jogo com gráfico SVG comparativo; scroll-to-top + restauração de posição; suporte a `XBUTTON1/2` e `Alt+Setas` sem disparo duplo; feedback visual e toast no botão Atualizar. |
| **Single-Instance** | Corrigir app abrindo só no Gerenciador de Tarefas | Implementado `single_instance.rs` com evento nomeado cross-elevation (`Local\VONRYX_SHOW_WINDOW`, SDDL) para acordar a janela existente na bandeja sem colisão do WebView2. |
| **Paleta Roxo + Laranja** | Trocar tema de vermelho/ciano para Roxo (`#A855F7`) e Laranja (`#FF7A18`) | Conversão completa do app (`App.css`, `App.tsx`) e do relatório HTML para violeta-obsidiana (`#07050C`), roxo e laranja, preservando os ícones do Editor 2. |
| **Showcase Completo no App** | Usar a mesma página HTML interativa original (só mudando as cores) | Portada integralmente a arquitetura do Showcase original (`build_web.py`) para `report-template/report.html` + `report.rs` enriquecido com `hero_url`, gêneros, estúdio e ano, validada com 0 erros JS no Chrome headless. |
| **Otimização Windows 1-Clique + Fallback Anti-Cheat** | Aplicar ajustes seguros do Windows e não perder sessões em jogos anti-cheat | Criado `tweaks.rs` (5 ajustes seguros com backup imutável + Reverter/Reverter tudo) e `telemetry.rs` (PDH `PdhAddEnglishCounterW` GPU 3D % + VRAM GB + CPU % em paralelo, enriquecendo sessões normais e assumindo como fallback em jogos como BF6). |
| **Otimizador por Jogo 1-Clique** | Botão fácil para aplicar melhorias sugeridas direto nos jogos | Criado `game_optimizer.rs` (14 perfis dedicados + detector genérico Unreal Engine — 15 jogos reais detectados no PC de testes), presets `Qualidade / Recomendado ★ / Máximo FPS`, diff transparente `Atual → Novo`, guarda contra jogo aberto, backup byte-a-byte e botão **Reverter original**. |

---

## 3. Entregas do Editor 2 — Identidade Visual, Animações, Design Lab e Overlay

*(Consolidado integralmente da conversa `82362d3e-ba90-46eb-a841-b9576a1ee198`)*

| Fase | Pedido do Usuário no Outro Editor | O que foi implementado |
| :--- | :--- | :--- |
| **Exploração de Ícones (00 a 05)** | *"Veja se tem algum que sirva para ícones... encontre algo que tenha a cara do nosso app... Faça todas, quero comparar"* | Criação e renderização de 6 conceitos completos (`00 Original`, `01 Laser Blade V`, `02 Telemetry Ring`, `03 Frametime Pulse`, `04 Obsidian Monolith`, `05 Monolith Ring`) com previews em tamanhos reais (16px bandeja até 1024px) e comparador interativo lado a lado. |
| **Escolha #04 & Animações do V** | *"Gostei do nº 4. Eu imaginei a linha interna do V acendendo do centro do V até em cima pelas duas partes... mais lento e sem aquela parte azul... a luz pode circular o V... Gostei b2, faça o núcleo pulsar"* | Implementação de `MonolithMark.tsx` (SVG vetorial fiel ao Monolith #04 com ignição ascendente do vértice do V, modo `pulse`, modo `hover`, `SplashScreen` de entrada e loader **2B Border-Beam** com feixes orbitando a borda enquanto o núcleo pulsa). |
| **Adaptação Roxo & Laranja** | *"Mudei as cores do app, adapte os ícones e animações nas novas cores"* | Recoloração 1:1 do ícone master `#04` para violeta-obsidiana (`#07050C`), núcleo ultravioleta (`#A855F7` / `#E9D5FF`) e reflexo metálico laranja solar (`#FF7A18` / `#FF9842`) no chanfro superior direito; regeneração de todo o pacote `src-tauri/icons/*`, `public/favicon.svg`, `MonolithMark.tsx` e SVG do `report.html`. |
| **Overlay In-Game (5 Estilos)** | *"O que acha de um overlay? Faça e me dê as ideias como fez com os ícones... gostei de todas elas, deixe que o usuário escolha qual usar"* | Sistema completo de overlay transparente click-through anti-cheat safe (`overlay.rs`, `OverlayApp.tsx`, `overlay.css`) com **5 estilos selecionáveis** (`01 Laser Pill`, `02 Telemetry Strip`, `03 Cockpit Card`, `04 Stealth Floating`, `05 Dynamic Pulse Dock`), posição nos 4 cantos, opacidade, prévia ao vivo, simulador de stutter e atalhos globais Win32 (`Alt+Shift+O` e `Alt+Shift+P`). |
| **Arquivo Design Lab** | *"E salve todos estes documentos de comparação que você gerou"* | Tudo organizado permanentemente em `C:\Dev\VONRYX\docs\design-lab/` (`index.html`, `comparar-icones.html`, `preview-animacao-monolith.html`, `comparar-overlays.html`, `comparativo-icones.md` e todas as pastas `icones/00..05` + `04-roxo-laranja`). |
| **Correções Reais do Overlay** | *"O overlay veio junto com o app, sem eu usar o atalho, e cadê os FPS? ... o jogo claramente rodando a mais de 100fps e ele mostrando 10 20"* | 1) Criação **lazy** da janela overlay + checagem de foco real (`GetForegroundWindow`) para só aparecer sobre o jogo em captura.<br>2) Streaming ao vivo via `--output_stdout` do PresentMon.<br>3) **Descoberta crítica no Delta Force:** mouses 1000–8000 Hz inundavam o ETW sem `--no_track_input`, estourando o buffer padrão (`2048`) e derrubando leituras para 10–20 FPS falsos → corrigido com `--no_track_input --set_circular_buffer_size 16384`, janela móvel de 1s ignorando Alt+Tab (`>= 500 ms`) e loop Win32 otimizado. |

---

## 4. Principais Bugs Reais Encontrados e Resolvidos

1. **Capa em branco no Battlefield 6:** a URL legada da Steam retornava `HTTP 200` com um placeholder cinza de 1.655 bytes → resolvido usando `IStoreBrowseService/GetItems/v1/` (URLs com hash) + validação `HEAD` exigindo `Content-Length >= 5000`.
2. **ReBAR/SAM não detectado via WMI:** `Win32_DeviceMemoryAddress` trunca endereços 64-bit → resolvido lendo `ResType_MemLarge` direto da API `cfgmgr32.dll`.
3. **HDD externo USB gerando alerta de HD interno:** diferenciado via `MSFT_PhysicalDisk.BusType == 7` (`HDD (USB)` / `SSD (USB)`).
4. **Glow quadrado no `ScoreRing`:** `overflow: hidden` padrão do SVG + CSS `drop-shadow` cortava o brilho → substituído por `overflow: visible` + `<filter x="-45%" y="-45%" width="190%" height="190%">`.
5. **App abrindo invisível só no Gerenciador de Tarefas:** colisão do WebView2 quando uma instância elevada já estava na bandeja → resolvido com `single_instance.rs` + SDDL permitindo sinalização cross-elevation.
6. **Leitura falsa de 10–20 FPS no overlay (Delta Force):** estouro do buffer ETW do PresentMon 2.6.0 com polling rate alto de mouse → corrigido com `--no_track_input --set_circular_buffer_size 16384` e filtro de pausas Alt+Tab.
7. **Detalhe do jogo abrindo rolado + botão Voltar do mouse falhando:** corrigido com reset/restauração de `mainRef.current.scrollTop` + `history.pushState`/`popstate` + `mouseup` (`button 3/4`) com guarda de deduplicação de 30 ms.
8. **Câmera lenta em *The Witcher 3* em iGPU Intel UHD 770 (`v0.2.0`):** ativar `FSRFramegen=1`, `AMDAntiLag=1` e elevar `GrassDensity` para `4500` numa iGPU de 2 GB VRAM derrubava o frame pacing para câmera lenta → resolvido com detecção de iGPU/baixa VRAM (`HwProfile::is_integrated_or_low_end`), desativação de FrameGen/Anti-Lag incompatíveis, correção de `[Engine] LimitFPS`, enum oficial `[PostProcess] AAMode` (`5=FSR2 / 6=DLSS / 7=XeSS`) e sugestão de escala para **720p/900p** (subindo a gameplay real no PC de teste de ~14–16 FPS para ~27–39,5 FPS).
9. **Overlay preso na tela e "overlay fantasma" (`v0.2.0`):** `144 FPS · PRÉVIA` ficava sobreposto ao `60 FPS` real e o overlay não sumia ao desativar → resolvido impedindo renderização de `sim` fora do modo prévia, trocando `filter: drop-shadow` por `text-shadow` / `opacity` (sem rastro no DirectComposition transparente do WebView2) e forçando `ShowWindow(SW_HIDE)`.
10. **Overlay sem FPS e sessão salva com `0 FPS` no modo standalone sem Admin (`v0.2.0`):** o PresentMon 2.6.0 abre `--output_file` com lock exclusivo (`ERROR_SHARING_VIOLATION`), bloqueando tanto o `SharedCsvTail` do overlay quanto o parser final e deixando `presentmon.exe` órfão → resolvido com helper PowerShell elevado que roda `--output_stdout`, grava o CSV com `FileShare.ReadWrite | Delete` (flush a cada 250ms) e encerra o PresentMon limpo via arquivos `.stop` / `.done`.
11. **Picos de tela de carregamento (439,9 FPS) inflando média e máxima (`v0.2.0`):** 8 segundos de loading no Witcher 3 geravam 40% dos quadros da sessão inteira → resolvido com filtro por mediana + teto/piso de outliers (`gameplay_stats_from_timeline`), exibindo **FPS médio / mínimo / máximo in-game** e alternância **Só in-game / Sessão completa** no gráfico.

---

## 5. Entregas do Ciclo `v0.2.0` (01/12/2026)

| Área | O que foi entregue |
| :--- | :--- |
| **Temas Duais** | Seletor **Roxo & Laranja (`★ Oficial`)** e **Vermelho & Ciano (`Clássico`)** em **Ajustes**, aplicado ao vivo no app, splash, overlay (5 estilos) e Showcase HTML. |
| **UX da Biblioteca & Launcher** | Remoção do botão `Medir` da grade principal; botões **Jogar** (sem medir, suprimindo auto-monitor naquela execução) e **Jogar e medir** dentro do detalhe do jogo. |
| **Otimizador iGPU + Resolução** | Regras conscientes de hardware integrado/baixa VRAM + escala de resolução 720p/900p + validação dos enums oficiais `graphics.xml` do *The Witcher 3*. |
| **FPS In-Game (Médio / Mín / Máx)** | Expansão dos KPIs para 4×2 com filtro automático de menus/loading (funciona também em sessões já salvas) e toggle no gráfico + atualização do Showcase HTML. |
| **Overlay Blindado** | Fim do overlay preso/fantasma e streaming ao vivo de FPS mesmo no standalone não-elevado. |
| **Auto-Update & CI/CD** | `tauri-plugin-updater` com chaves Ed25519, checagem silenciosa (cooldown 6h, nunca em jogo), download automático + botão **Reiniciar e atualizar**, `CHANGELOG.md` e `.github/workflows/release.yml` com extração automática de release notes (build `v0.2.0` concluído com sucesso no GitHub Actions). |

---

## 6. Entregas dos Ciclos `v0.2.1` e `v0.2.2` (02/12/2026)

| Versão / Área | O que foi entregue |
| :--- | :--- |
| **`v0.2.1` — Auto-Update 100% Silencioso** | Mudado `installMode` para `"quiet"` (`/S /UPDATE /R`), aplicação automática 1,5s após download validado por Ed25519 e adiamento inteligente durante partidas (`try_install_deferred` ao encerrar captura). Validado em campo com atualização real `v0.2.0` → `v0.2.1` via GitHub Releases. |
| **`v0.2.2` — Instalador NSIS Oficial** | Corrigido `icon.ico` para o padrão Windows nativo (DIB 32-bit para `16..64px` + PNG para `256px`), criados `nsis/header.bmp` (`150×57`) e `nsis/sidebar.bmp` (`164×314`) na paleta oficial Roxo & Laranja, configurados `installerIcon`, `uninstallerIcon`, `headerImage` e `sidebarImage` no `tauri.conf.json` e ativada publicação automática (`releaseDraft: false`) no `release.yml`. |
| **Licença, Segurança & Distribuição** | Criados `LICENSE` (MIT, aprovado pela OSI) e `SECURITY.md` (política de privacidade zero-telemetria + Code Signing Policy). Enviado pedido de certificado gratuito à **SignPath Foundation** e submetido `VONRYX_0.2.2_x64-setup.exe` à **Microsoft Security Intelligence** (`Submission ID: 1ed22f26-4a49-425c-a2f5-768c75b589c8` → confirmado **100% limpo** pelo Microsoft Defender). Análise no VirusTotal confirmou **0 detecções em todos os grandes antivírus** (Microsoft, Kaspersky, BitDefender, ESET, Avast, AVG, Malwarebytes, McAfee, Sophos, Symantec, SentinelOne), identificando apenas falso positivo heurístico no Google Safe Browsing / 5 motores ML por NSIS ainda sem assinatura Authenticode — mantida intacta a automação zero-trabalho do usuário (`hooks.nsh`) aguardando aprovação do SignPath. |
| **Brand Kit Visual & Creative Suite** | Criado laboratório interativo `docs/design-lab/brand-kit.html` + artes oficiais em alta resolução em `docs/design-lab/brand-kit/` (**Brand Kit Visual**, **Tiny Workers Diorama** e **Motion-Freeze Studio**). |

---

## 7. Entregas do Ciclo `v0.3.0` (02/12/2026)

| Área | O que foi entregue |
| :--- | :--- |
| **Card PNG Compartilhável (1 Clique)** | Criado `src/shareCard.ts` + comando IPC `save_share_card`: gera card PNG 1200×675 no tema ativo (Roxo & Laranja ou Vermelho & Ciano) com hardware, FPS in-game, 1% Low, Mín–Máx, frametime, sparkline neon e delta `Antes → Depois`, copiando direto para a área de transferência (`Ctrl+V` no WhatsApp/Discord) e salvando em `%LOCALAPPDATA%\VONRYX\cards\`. |
| **Fluxo Automático `Antes → Depois`** | `apply_game_optimization` rotula automaticamente a última sessão sem rótulo como `Antes` e grava `pending_after_label: Some("Depois · <Perfil>")` no `backup.json`, consumido automaticamente por `capture.rs::finish()` na próxima captura do jogo. |
| **Catálogo Ampliado (+7 Jogos = 21 + Unreal)** | Adicionados 3 novos parsers (`ValveKv`, `XmlTextTag`, `JsonCyberpunk`) e 7 perfis dedicados hardware-aware: *Counter-Strike 2*, *Valorant*, *Fortnite*, *Red Dead Redemption 2*, *Cyberpunk 2077*, *Elden Ring* e *Call of Duty / Warzone*. |
| **Landing Page GitHub Pages** | Criado `docs/index.html` pronto para `https://holopocran.github.io/Vonryx/` com botão de download dinâmico via GitHub Releases API, alternância suave de 600ms entre os dois temas oficiais, prévia interativa dos 5 overlays e guia transparente de SmartScreen + crédito SignPath. |
| **Brand Kit Visual Animado (Swiss Bento)** | Adicionada Seção `00` ao vivo em `docs/design-lab/brand-kit.html` fiel ao layout/motion Swiss Bento (hero neon com sheen sweep, Monolith V girando em 3D `rotateY`, clear-space pulsante, padrão infinito, morfismo `Aa`, mockup Tiny Workers flutuante, ícones em pop sequencial, badge neon e acordeão de paleta com cópia HEX + Play/Pause + crossfade 600ms). |

---

## 8. Estado Atual (`v0.3.0`)

- **Repositório público:** `https://github.com/Holopocran/Vonryx` (branch `main`, tags `v0.1.0`, `v0.2.0`, `v0.2.1`, `v0.2.2`, `v0.3.0`, licença MIT)
- **Testes automatizados Rust:** **31 testes** em `src-tauri/src/*.rs` (métricas, captura, overlay, otimizador com 10 parsers, diagnóstico, tweaks e updater).
- **Release CI/CD (`Release VONRYX`):** publicação automática em tags `v*.*.*` gerando `VONRYX_*_x64-setup.exe` com identidade visual oficial, assinatura Ed25519 `.sig` e `latest.json` para auto-update silencioso.

---

## 9. Próximos Passos (Pós-v0.3.0)

- **Assinatura Authenticode via SignPath Foundation:** integrar `signpath/github-action-submit-signing-request@v3` no `.github/workflows/release.yml` assim que o pedido for aprovado, zerando os avisos de SmartScreen/Safe Browsing em qualquer PC Windows.
- **Mais perfis de jogos:** *Forza Horizon 5*, *Apex Legends*, *League of Legends*, *Baldur's Gate 3* e *Delta Force*.
