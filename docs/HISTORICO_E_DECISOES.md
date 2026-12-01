# VONRYX — Histórico Consolidado, Decisões e Encerramento

Este documento consolida **todo o trabalho realizado nos dois editores/terminais** durante a criação do **VONRYX v0.1.0**, incluindo a origem do projeto, cada pedido do usuário, decisões técnicas, correções de bugs reais e próximos passos para futuras versões.

---

## 1. Origem do Projeto

O VONRYX nasceu a partir de uma maratona real de diagnóstico, correção de estabilidade e benchmarks em jogos realizada no PC de testes (**AMD Ryzen 7 5700X3D · AMD Radeon RX 9070 XT 16 GB · 32 GB DDR4 @ 3133 MT/s · ASUS ROG STRIX B550-F GAMING WIFI II · Monitor 2560×1080 @ 200 Hz · Windows 11 Pro build 26300**), originalmente organizada em `C:\Games\Lichii-Frizti-v2\relatorio-otimizacao\` (`Showcase_Otimizacao_PC_ROG.html` / `build_web.py`).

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

---

## 5. Estado Final de Encerramento (v0.1.0)

- **Pasta oficial do projeto:** `C:\Dev\VONRYX`
- **Testes automatizados Rust:** **22/22 passando** (`cargo test`), 0 avisos de compilação.
- **Build de produção (`pnpm tauri build`):** concluído com sucesso (exit code 0) após integração das entregas dos dois editores:
  - Executável: `C:\Dev\VONRYX\src-tauri\target\release\vonryx.exe` (`6.415.360 bytes`, `30/11/2026 03:53`)
  - Instalador NSIS: `C:\Dev\VONRYX\src-tauri\target\release\bundle\nsis\VONRYX_0.1.0_x64-setup.exe` (`2.612.623 bytes`, `30/11/2026 03:53`)
- **Controle de versão (Git):** repositório inicializado em `C:\Dev\VONRYX\.git`, ainda sem commit inicial (`git add -A && git commit` pronto para fazer quando desejar).

---

## 6. Roadmap Sugerido para v0.2 (Próximo Ciclo)

- **Fluxo guiado "Antes → Otimizar → Depois":** ao clicar em "Testar otimização", rotular automaticamente a sessão anterior como `Antes` e a próxima sessão após aplicar o perfil como `Depois · <Perfil>`, gerando o comparativo no Showcase sem renomear nada.
- **Ampliação do catálogo de jogos no `game_optimizer.rs`:** adicionar perfis dedicados para *Cyberpunk 2077*, *Red Dead Redemption 2*, *Call of Duty*, *Counter-Strike 2*, *Valorant*, *Fortnite*, *Elden Ring* e *Forza Horizon 5*.
- **Validação em campo do overlay pós-fix:** confirmar o comportamento em jogos fullscreen exclusivo vs. borderless e com Frame Generation ativo.
- **Publicação & Assinatura:** criar primeiro commit/tag `v0.1.0`, configurar GitHub Releases + auto-updater do Tauri e (opcionalmente) assinatura de código para remover aviso do SmartScreen em outros PCs.
