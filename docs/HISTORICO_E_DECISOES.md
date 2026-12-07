# VONRYX — Histórico Consolidado e Decisões Técnicas

Este documento consolida toda a evolução do **VONRYX (`v0.1.0` → `v0.3.2-20`)**, registrando a origem do projeto, as decisões de arquitetura, os principais bugs resolvidos em campo e a transformação visual e funcional do aplicativo.

---

## 1. Origem do Projeto

O VONRYX nasceu de uma maratona real de diagnóstico, estabilidade e benchmarks em jogos no PC de testes (**AMD Ryzen 7 5700X3D · AMD Radeon RX 9070 XT 16 GB · 32 GB DDR4 @ 3133 MT/s · ASUS ROG STRIX B550-F GAMING WIFI II · Monitor 2560×1080 @ 200 Hz · Windows 11 Pro**), evoluindo de um protótipo web estático (`Showcase_Otimizacao_PC_ROG.html`) para um aplicativo desktop nativo Windows em **`C:\Dev\VONRYX`**.

---

## 2. Linha do Tempo de Releases

| Ciclo | Marco Principal | Entregas Chave |
| :--- | :--- | :--- |
| **`v0.1.0`** | MVP nativo Windows | Shell Tauri 2 + Rust + React, Intel PresentMon 2.6.0, diagnóstico via WMI + `cfgmgr32.dll` (ReBAR/SAM real), 8 launchers, `single_instance.rs` cross-elevation (SDDL), 5 ajustes seguros do Windows, fallback PDH anti-cheat, 14 perfis iniciais do otimizador e 5 estilos de overlay + Design Lab (`Obsidian Monolith #04`). |
| **`v0.2.0` → `v0.2.2`** | Otimizador iGPU, Auto-Update Ed25519 e NSIS Oficial | Filtro automático de FPS `in-game` (descartando loading/menus 2D), otimizador consciente de iGPU/baixa VRAM (720p/900p + enums corretos), auto-update Ed25519 (`tauri-plugin-updater` + `release.yml`), instalador NSIS oficial (`icon.ico` DIB32, `header.bmp`, `sidebar.bmp`), `LICENSE` MIT, `SECURITY.md`, confirmação limpa na Microsoft Security Intelligence e pedido SignPath Foundation. |
| **`v0.3.0` → `v0.3.1`** | Card PNG, 21 Perfis, Landing Page e Estabilidade do Overlay | Card PNG 1200×675 (`shareCard.ts`), fluxo automático `Antes → Depois`, 21 perfis dedicados + Unreal Engine, alinhamento do overlay nos 4 cantos em qualquer DPI/escala e sistema de logs locais (`logger.rs`). |
| **`v0.3.2-1` → `v0.3.2-12`** | Zero-PowerShell, Pro Telemetry, 100% dos Jogos e Otimizador Preciso | **Fim dos falsos positivos do Defender** (`win_elevate.rs` + `--capture-relay`, `PowerShell spawns: 0`); PresentMon standby desde o boot (captura FPS real em jogos anti-cheat como *Battlefield 6*); **Overlay `06 · Pro Telemetry`** + sensores nativos **AMD ADL2 / NVIDIA NVML** + leitura passiva Afterburner/RTSS (removido OSD fantasma no RTSS e modo prévia simulada); otimizador em **100% dos jogos** (Universal Windows + Runtime + *Delta Force* + *Zelda on PC*); **6 fontes de metadados** (Steam, Xbox, GOG, LaunchBox GamesDB, CheapShark + SteamGridDB/RAWG + upload manual); otimizações para **144/200/240/360+ Hz** e preservação de perfil salvo + correção de drift CDO Unreal Engine. |
| **`v0.3.2-13` → `v0.3.2-16`** | UX Estilo EA App, Recomendação na 1ª Abertura e Minecraft Java | Minimizar para bandeja ao abrir jogo e reabrir automaticamente ao encerrar (`restore_on_exit`); recomendação personalizada da melhor opção (`Qualidade` / `Equilibrado` / `Máximo FPS`) na primeira abertura de cada jogo; limpeza do resumo e botão único **Atualizar** em Metadados; suporte completo a **Minecraft Java Edition** (**SKlauncher**, Prism, Modrinth, TLauncher e Oficial), ignorando `SKlauncher.jar` para medir o `javaw.exe` real do jogo e perfil dedicado para `options.txt`. |
| **`v0.3.2-17` → `v0.3.2-18`** | Unslop Grafite Fosco, Identidade Única e Biblioteca Playnite | Redesign integral da interface desktop com **Unslop** (rampa neutra grafite `#0f0f10` / `#141415` / `#19191b` / `#232325`, grade `4 px`, Inter + JetBrains Mono `tabular-nums`, Chakra Petch apenas na marca `VONRYX`, ícones SVG 16 px, zero glows/emojis/grade neon); consolidação na **identidade única oficial Roxo & Laranja**; **biblioteca estilo Playnite** com filtros multi-seleção, abas rápidas, ordenação, agrupamento, presets salvos, favoritos/ocultos e integração de **13 lojas PC incluindo jogos não instalados** (`sqlite_ro.rs` para GOG Galaxy, leitor LiteDB v4 próprio para Playnite, Epic `catcache.bin`, Steam `appinfo.vdf` + `localconfig.vdf`) com botão **Instalar** em 1 clique. |
| **`v0.3.2-19` → `v0.3.2-20`** | Auto-Updater Inteligente, Cards P/M/G, Relatório Unslop, Gráfico Preciso e Ultrawide | Entrega automática em segundo plano (boot 5 s + polling 15 min + pós-jogo) com aceitação explícita, botão **Parar monitoramento e reiniciar** funcional (salva sessão, limpa RTSS/overlay, encerra PresentMon standby e recupera em caso de UAC cancelado), agendamento **Ao fechar o jogo** e item dinâmico na bandeja; ano padronizado nas capas + seletor de tamanho **`P` / `M` / `G`**; **Relatório de Desempenho** reformulado em grafite fosco + PDF; mira do gráfico de FPS alinhada 1:1 ao cursor (`ResizeObserver` + `getScreenCTM`) com rótulo **`in-game`**; preenchimento fluido da biblioteca para telas **16:9, 21:9 ultrawide e 32:9**; site oficial e **Mapa Interativo do App (`docs/mapa.html`)** no padrão Unslop. |

---

## 3. Principais Decisões Técnicas e Bugs Resolvidos em Campo

1. **Zero PowerShell (`win_elevate.rs` + `--capture-relay`):** qualquer `Command::new("powershell")` disfarçado disparava heurísticas do Windows Defender. Migrar 100% da elevação para `ShellExecuteExW("runas")` eliminou falsos positivos mantendo o fluxo automático.
2. **PresentMon standby desde o boot:** anti-cheats modernos (ex.: EA Javelin no *Battlefield 6*) bloqueiam novas sessões ETW iniciadas após o carregamento do jogo. Abrir o daemon standby antes do jogo (com `--no_track_input --set_circular_buffer_size 32768`) permite medir FPS real sem perda de quadros mesmo com mouses 8000 Hz e monitores 200+ Hz.
3. **Overlay ultraleve sem `backdrop-filter`:** desfoque DWM e loops a 200 Hz na janela transparente competiam com `Independent Flip` em jogos DX12/Vulkan (*Rise of the Tomb Raider*), reduzindo artificialmente o FPS captado. Remover o blur, limitar telemetria a 4 Hz e ler sensores via AMD ADL2 / NVIDIA NVML resolveu completamente.
4. **Fim do OSD fantasma no RTSS:** escrever texto no slot OSD do RTSS sobrepunha layouts próprios do MSI Afterburner. Passamos a usar o RTSS/Afterburner estritamente em modo **leitura passiva** (`shared_mem.rs`), exibindo tudo de forma limpa no próprio overlay do VONRYX.
5. **Leitores nativos zero-dependência para bibliotecas PC (`sqlite_ro.rs` e LiteDB v4 em `library_sync.rs`):** usar `winsqlite3.dll` do próprio Windows e um leitor BSON LiteDB v4 em Rust puro permitiu importar 2.000+ jogos de GOG Galaxy, Playnite, Epic (`catcache.bin`) e Steam (`appinfo.vdf` v39/v40/v41) em ~870 ms sem inchar o instalador (~3,5 MB).
6. **Atualização segura sem perder sessões nem travar binários:** o botão de reiniciar durante captura antes era bloqueado no frontend e `capture::shutdown` podia disputar com o `spawn_monitor`. Introduzir `shutting_down` + `capture::stop_and_shutdown` + `overlay::shutdown_for_update` + `update.install(&bytes)` por referência garantiu salvamento limpo da sessão, zero file locks no NSIS e recuperação automática caso o UAC seja cancelado.
7. **Precisão 1:1 no gráfico SVG de telemetria:** um `viewBox` fixo de `900×256` em monitores ultrawide criava margens vazias laterais que deslocavam o cursor em relação ao ponto exibido. Medir a largura real via `ResizeObserver` e converter o mouse via `svg.getScreenCTM().inverse()` eliminou qualquer deriva.
8. **Identidade visual única em grafite fosco (Unslop):** consolidar os 8 temas antigos no único tema oficial **Roxo & Laranja sobre grafite fosco** reduziu complexidade visual, eliminou ruído de glows/gradientes e alinhou app, overlay, relatório HTML e site oficial em um único sistema de design.

---

## 4. Estado Atual (`v0.3.2-20`)

- **Repositório público:** `https://github.com/Holopocran/Vonryx` (branch `main`, licença MIT)
- **Módulos backend:** **21 módulos Rust** · **49 comandos IPC** · **0 spawns de PowerShell**
- **Testes automatizados Rust:** **59 testes unitários** passando com 0 avisos
- **Site & Mapa do App:** `docs/index.html`, `docs/mapa.html`, `docs/releases.html`, `docs/changelog.html`, `docs/seguranca.html` unificados no design system grafite fosco (`docs/site.css`)

---

## 5. Próximos Passos

- **Assinatura Authenticode via SignPath Foundation:** integrar `signpath/github-action-submit-signing-request@v3` no `.github/workflows/release.yml` assim que o certificado for emitido, zerando avisos de SmartScreen na primeira instalação.
- **Expansão contínua de perfis dedicados:** adicionar novos perfis de configuração nativa conforme novos lançamentos populares chegam ao PC.
