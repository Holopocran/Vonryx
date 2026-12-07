# Changelog — VONRYX

Todas as mudanças relevantes de cada versão do **VONRYX**.

## [0.3.2] - 2026-12-07

### Novidades
- **Atualizações entregues automaticamente em segundo plano (só aceitar e reiniciar):** o VONRYX agora verifica novas versões automaticamente ao iniciar, a cada 15 minutos em segundo plano e logo após o encerramento de partidas (nunca durante o jogo), baixa e valida a assinatura Ed25519 silenciosamente e avisa no banner, na barra superior e na bandeja do sistema com os destaques da versão — sem exigir download manual nem reiniciar de surpresa. Também é possível agendar **Ao fechar o jogo** durante uma partida para aplicar assim que o jogo encerrar.
- **Tamanho dos cards configurável na biblioteca (Pequeno, Médio e Grande) + ano padronizado na capa:** novo seletor **P / M / G** ao lado do alternador Grade/Lista na aba **Jogos** (salvo automaticamente) para ajustar a densidade dos cards entre compacto, padrão e vitrine; o canto superior direito das capas agora exibe sempre o **ano de lançamento** de forma consistente.
- **Relatório de desempenho reformulado no padrão Unslop (grafite fosco) + Salvar PDF:** a página gerada por **Gerar minha página** foi redesenhada do zero na mesma identidade grafite fosco do aplicativo (`Inter` + `JetBrains Mono` com números tabulares, ícones lineares 16px, sem partículas, grade neon, brilhos ou gradientes), trazendo resumo de setup e saúde lado a lado, gráficos de FPS de 256px com linha de mira interativa, placar tabular comparativo e botão **Salvar PDF**.
- **Biblioteca estilo Playnite com filtros, ordenação, agrupamento, presets e jogos não instalados:** nova barra de filtros na aba **Jogos** com abas rápidas (*Instalados* por padrão, *Todos*, *Não instalados*, *Otimizados* e *Favoritos*), busca por nome/estúdio/gênero, painel expansível de filtros multi-seleção por loja, gênero e estado, ordenação (Nome A–Z/Z–A, Última sessão, Maior FPS, Mais jogados, Ano, Loja), agrupamento (Loja, Instalação, Gênero, Letra, Otimização), favoritos/ocultos, **Presets de filtro salvos** e carregamento progressivo com lazy loading para bibliotecas com mais de 1.000 jogos.
- **Integrações expandidas de lojas PC (incluindo jogos não instalados) + instalação em 1 clique:** nova seção **Ajustes → Integrações de jogos** com suporte a **Steam** (inclusive `appinfo.vdf` / `localconfig.vdf` para perfis privados, além de SteamID64 / Steam Web API opcional), **Epic Games** (`catcache.bin` com capas e banners nativos), **GOG Galaxy** (`galaxy-2.0.db` somente leitura via `winsqlite3.dll`), **Playnite** (leitor LiteDB v4 somente leitura da biblioteca PC local), **EA app**, **Ubisoft Connect**, **Xbox / MS Store**, **Battle.net**, **Riot Games**, **Amazon Games**, **itch.io**, **Rockstar** e **Minecraft**, com botão **Instalar** em 1 clique nos jogos não instalados.
- **Suporte completo a Minecraft Java Edition (SKlauncher, Prism, Modrinth, TLauncher e Oficial):** detecção automática de `%APPDATA%\.minecraft` na biblioteca, abertura direta pelo **SKlauncher** (inclusive via `SKlauncher.jar` + JRE interno), monitoramento automático de FPS no processo `javaw.exe` (ignorando o launcher e funcionando com Java interno ou externo), busca de metadados oficiais do *Minecraft* (sem confundir com *Minecraft Dungeons*) e perfil dedicado no Otimizador por Jogo (`options.txt`, respeitando a instância ativa no `launcher_profiles.json`).
- **Melhor opção personalizada para cada jogo na primeira abertura:** ao abrir um jogo pela primeira vez (ainda sem perfil salvo), o otimizador agora analisa o estilo/gêneros do jogo, sua GPU/VRAM, a taxa de atualização do monitor e sessões anteriores para pré-selecionar automaticamente a melhor opção (*Qualidade*, *Equilibrado* ou *Máximo FPS*), mover o destaque `★` para ela e explicar por que aquela é a escolha ideal para aquele título no seu PC.
- **Minimizar para a bandeja ao jogar e reabrir ao encerrar (estilo EA App):** ao clicar em **Jogar** ou **Jogar e medir**, o VONRYX agora recolhe automaticamente para a área de notificação do Windows para não atrapalhar o jogo, e volta sozinho para a tela assim que o jogo ou o monitoramento terminar (já exibindo a nova sessão medida).
- **Nova fonte de metadados — LaunchBox GamesDB (gratuita, sem chave):** adicionada a base comunitária **LaunchBox GamesDB** ativada por padrão em **Ajustes → Fontes de metadados**, com busca direta de capas Box Art em alta resolução, banners fanart 1080p/4K, estúdio, gêneros e ano — cobrindo PC, consoles e jogos emulados (como *The Legend of Zelda: Breath of the Wild* / *Zelda on PC*).
- **Upload manual de capa e banner nos Metadados:** agora é possível subir ou arrastar imagens diretamente do computador (`PNG`, `JPG`, `WebP`, `GIF`) na janela **Metadados** de qualquer jogo — ideal para jogos emulados ou fora das lojas tradicionais — com pré-visualização imediata, otimização automática e salvamento offline permanente.
- **8 temas duplos completos + seletor compacto inteligente e Galeria de Temas:** adicionadas as 6 novas combinações em conjunto (*Esmeralda & Dourado*, *Azul & Magenta*, *Âmbar & Gelo*, *Lima & Violeta*, *Turquesa & Coral* e *Titânio & Brasa*) integradas em todo o app, logo Monolith, overlay, cartões PNG e OSD do RTSS, com barra compacta de troca instantânea em 1 clique nos Ajustes e modal **Galeria de Temas** para não ocupar espaço na página.
- **Otimizador em 1 clique agora disponível em 100% dos jogos (Universal Windows + Runtime + Zelda on PC):** todos os jogos da biblioteca — inclusive jogos sem arquivo de perfil dedicado ou adicionados manualmente — agora trazem os perfis *Recomendado*, *Máximo FPS* e *Qualidade* com reversão em 1 clique, aplicando GPU de Alto Desempenho do Windows, otimizações de janela (Flip Model / VRR), escala DPI nativa, modo de tela cheia direta e boost automático de prioridade de CPU, precisão de timer (1 ms) e energia enquanto o jogo estiver rodando. Também foi adicionado perfil dedicado para *Zelda on PC* (`settings.ini`: FPS++, Fixação de Threads, Sombras, Anti-Aliasing e AMD FSR 3 Frame Generation).
- **Perfil dedicado para *Delta Force* no Otimizador por Jogo (22 jogos + fallback Unreal ampliado):** lê o `UserSystemSettingHD.ini` diretamente na pasta de instalação do jogo e calibra Taxa de atualização, V-Sync, Névoa Volumétrica, Iluminação Global, Sombras, Reflexos, Partículas, Texturas e Desfoque ao Mirar nos perfis *Recomendado*, *Máximo FPS* e *Qualidade*, com backup automático e reversão em 1 clique. O detector genérico Unreal Engine também passou a encontrar configurações salvas dentro da pasta de instalação.
- **Overlay estilo Afterburner/RTSS (`06 · Pro Telemetry`) + sensores completos nativos:** novo estilo de overlay com leitura técnica completa (Temperatura, Clock, Watts e Ventoinha da GPU via driver oficial AMD/NVIDIA, Clock/Uso/Temp da CPU, VRAM, RAM, API gráfica `D3D12`/`D3D11`/`Vulkan`, 1%/0,1% Low e gráfico de frametime), controle de **Tamanho (`80%–130%`)**, seletor de **Métricas exibidas** e integração automática via Shared Memory oficial com **MSI Afterburner** e **RivaTuner Statistics Server (RTSS)** (incluindo fallback de FPS e espelhamento opcional no OSD do RTSS para Tela Cheia Exclusiva).
- **Fontes de metadados configuráveis e busca direta no app:** além da **Steam**, o VONRYX agora consulta automaticamente **Xbox / Microsoft Store**, **GOG Catalog** e **CheapShark** (cobrindo jogos como *Roblox*, *Asphalt Legends Unite*, Game Pass e títulos fora da Steam), com suporte opcional a **SteamGridDB** e **RAWG.io** em **Ajustes → Fontes de metadados** e botão **Baixar metadados** na página de cada jogo para escolher capa, banner, estúdio, ano e gêneros direto no app.
- **Nova Página Personalizada (Showcase VONRYX):** redesenhada do zero com a identidade visual oficial do aplicativo — troca ao vivo entre **★ Roxo & Laranja** e **Vermelho & Ciano** com onda neon, partículas animadas, Score Ring, ficha de setup, saúde do sistema, gráficos interativos atualizados ao alternar sessões e placar filtrável.

### Correções
- **Botão "Parar monitoramento e reiniciar" funcionando de ponta a ponta:** clicar para atualizar enquanto um jogo está sendo monitorado agora realmente encerra a captura com segurança (salvando a sessão em andamento), limpa o OSD do RTSS, oculta o overlay, finaliza o PresentMon standby sem deixar processos ou arquivos travados, aplica o instalador silencioso e reabre o VONRYX já atualizado. Em caso de cancelamento (como UAC recusado), a atualização permanece pronta em memória para tentar novamente sem baixar de novo.
- **Perfil salvo de otimização preservado e visível em todo o app:** ao abrir um jogo já otimizado, o otimizador agora seleciona automaticamente o perfil salvo (em vez de voltar sempre para *Recomendado*), marca com `✓` a aba do perfil ativo, exibe data/hora do salvamento e diferencia claramente entre *Perfil ativo e salvo*, *Trocar perfil* e *Reaplicar*. Corrigida também a detecção de chaves omitidas pela Unreal Engine ao salvar valores padrão (ex.: *Delta Force*), que antes gerava falsos ajustes pendentes após jogar. O perfil ativo (`⚡ Máximo FPS`, `⚡ Recomendado`, `⚡ Qualidade`) agora aparece nos cards da biblioteca, na lista, no banner da página do jogo e no contador de jogos otimizados do Painel.
- **Fim do overlay fantasma no RTSS + controle direto ON/OFF pelo usuário:** removida a injeção de texto no OSD do RivaTuner (que causava sobreposição fantasma sobre layouts próprios do Afterburner/RTSS) e o interruptor redundante em Ajustes — a leitura de sensores do Afterburner e FPS do RTSS continua 100% automática e silenciosa por baixo dos panos no próprio overlay do VONRYX (com limpeza automática de qualquer slot antigo `"VONRYX"` ao abrir/sair). Removido também o botão **Testar na tela** e o modo de prévia simulada: o usuário liga e desliga o overlay diretamente em Ajustes, na bandeja ou em jogo com `Alt+Shift+O` de forma sincronizada.
- **Galeria de Temas sem cortes + seleção de texto em popups + capa limpa:** corrigido o limite de largura que espremia e cortava os cartões da **Galeria de Temas**, alterado o fechamento por clique no fundo de todos os modais para ignorar gestos iniciados dentro da janela (selecionar ou arrastar texto nunca mais fecha o popup), e removido o botão `✕` que ficava sobreposto ao FPS na capa dos jogos manuais (movido para a barra de ações dentro da página do jogo).
- **Overlay sem impacto em jogos DX12/Vulkan (`Independent Flip`) e uso real de GPU corrigido:** removidos `backdrop-filter: blur` e animações contínuas a 200 Hz na janela transparente do overlay (que causavam disputa de composição no DWM/MPO e faziam o PresentMon registrar FPS muito abaixo do real em jogos DX12 como *Rise of the Tomb Raider*), reduzida a área da janela por estilo, otimizado o watcher do relay para consumo ~0% de CPU e priorizado o sensor nativo de hardware (AMD ADL2 / NVIDIA NVML / PDH) para exibir o uso real de GPU%.
- **Abertura do *Grand Theft Auto V* / jogos Rockstar corrigida:** jogos do Rockstar Games Launcher agora abrem pelo redirecionador oficial (`PlayGTAV.exe` / Rockstar Games Launcher) em vez do executável direto do jogo, eliminando o erro `ERR_NO_LAUNCHER` e garantindo a medição correta do processo principal.
- **Busca e download de metadados corrigidos e 5× mais rápidos:** corrigido o loop infinito que mantinha a janela **Baixar metadados** carregando eternamente (re-disparo a cada atualização de status) e paralelizadas todas as fontes (Steam, Xbox em lote único, GOG, SteamGridDB e RAWG) para exibir os resultados em ~1–2 s.
- **FPS ao vivo em jogos com anti-cheat (ex.: *Battlefield 6*):** a sessão de telemetria agora fica pronta desde a abertura do VONRYX (antes do jogo iniciar), permitindo captar FPS real mesmo em jogos cujo anti-cheat bloqueia novas sessões iniciadas depois do lançamento do jogo.
- **Fim do falso positivo no Windows Defender:** removidas todas as chamadas ocultas a PowerShell e scripts temporários, trocando por elevação nativa do Windows diretamente no aplicativo.
- **Reabertura automática após atualização corrigida:** corrigida falha no hook pós-instalação do instalador que impedia o VONRYX de reabrir sozinho após aplicar uma atualização automática silenciosa (inclusive quando iniciado minimizado com o Windows).
- **Overlay pelo atalho (`Alt+Shift+O`) captando FPS real em qualquer jogo:** ativar o overlay pelo atalho agora inicia automaticamente a medição real no jogo em primeiro plano (inclusive jogos fora da biblioteca, jogos UWP/Xbox e após troca de tela/Alt+Tab), sem cair na prévia simulada.
- **Adicionar jogos manualmente corrigido:** corrigido o erro em que a tela escurecia sem exibir a janela de seleção ao clicar em **+ Adicionar**, além de melhorar a abertura do seletor de arquivos `.exe` do Windows.
- **Atalho garantido no Menu Iniciar do Windows:** o instalador agora garante a criação do atalho `VONRYX` no Menu Iniciar tanto em instalações novas quanto após atualizações automáticas silenciosas.

### Melhorias
- **Identidade visual única oficial (Roxo & Laranja sobre grafite fosco):** removidos os 7 temas secundários, a barra de troca e a Galeria de Temas — o VONRYX agora mantém uma identidade visual única, limpa e consistente no app, overlay, cartões PNG e Showcase.
- **Interface redesenhada em grafite fosco (Unslop):** todas as telas do app (*Barra superior*, *Menu lateral*, *Jogos*, *Detalhes do jogo*, *Painel*, *Diagnóstico*, *Sessões*, *Ajustes* e modais) foram refinadas sobre uma rampa neutra grafite (`#0f0f10` / `#141415` / `#19191b` / `#232325`) com bordas hairline, removendo grade de fundo, manchas radiais, barra laser, glows neon e pulsos ociosos; todos os 8 temas continuam disponíveis com destaque nas cores de seleção, gráficos, Score Ring e logo Monolith (com contraste AA garantido nos botões primários). Tipografia unificada em **Inter** + **JetBrains Mono** com números tabulares (`tabular-nums`) e *sentence case* (mantendo **Chakra Petch** na marca `VONRYX`), emojis substituídos por ícones lineares 16px, grade de espaçamento 4px, alinhamento uniforme de 820px nos Ajustes, gráfico de telemetria ampliado (`256px`) e transições com curva única sem blur.
- **Botão único "Atualizar" em Fontes de metadados:** substituídos os botões "Rebaixar tudo" e "Baixar faltantes" por um único botão **Atualizar**, que pula os jogos já completos e preenche apenas capa, banner, estúdio, gêneros e ano que ainda estiverem faltando (sem sobrescrever o que já existe).
- **Página Personalizada mais limpa e direta:** removida a lista excessiva de botões de sessões (e rótulos técnicos repetidos) nos cards de jogos do resumo, exibindo diretamente os indicadores e o gráfico da medição mais recente.
- **Histórico de sessões mais limpo:** removida a caixa de edição de rótulo repetida nos cards do histórico de sessões, mantendo a lista direta e organizada.
- **Otimização completa para monitores de alta taxa de atualização (144 / 200 / 240 / 360+ Hz):** rolagem inercial calibrada ao intervalo real de quadros da tela, compositing GPU nos cards da biblioteca, telemetria do overlay a 4 Hz, janela de 2000 frames para 1% e 0,1% Low precisos em 200+ FPS, buffer circular ampliado (32768) e gráfico de frametime / faixas de cor de FPS calibrados ao `Hz` real do monitor.
- **Card de captura lateral adaptado ao tema com botão Parar:** exibe apenas o nome do jogo no topo com indicador pulsante e botão **Parar** na cor secundária de cada tema (laranja em *Roxo & Laranja*, ciano em *Vermelho & Ciano*).
- **Rolagem suave nos menus e na biblioteca de jogos:** adicionada rolagem inercial suave adaptada à taxa de atualização do monitor (60–240 Hz), respeitando a opção de animações em Ajustes.
- **Campos de texto limpos:** removidos os textos de exemplo em marca d'água das caixas de diálogo e campos de formulário.
- **Otimizador por Jogo & Otimizador do Windows focados em resultado:** interface mais limpa e direta em 1 clique, sem exibir detalhes técnicos internos nem caminhos de arquivos.
- **Ajustes simplificados:** ferramentas de diagnóstico e pastas recolhidas em **Suporte**, e campo de nome personalizado com sugestão genérica.
- **Atalho `ESC` no aplicativo:** fecha os detalhes do jogo e retorna rapidamente para a biblioteca.

---

## [0.3.1] - 2026-12-03

### Correções
- **Posicionamento do Overlay nos 4 cantos + fim do corte no `01 · Laser Pill`:** reescrito o cálculo de monitor usando `MonitorFromWindow` + `GetMonitorInfoW` + `GetDpiForWindow` (em prévia acompanha o monitor do app respeitando a barra de tarefas; em jogo acompanha o monitor do jogo em primeiro plano), aumentada a área útil para `480×290` para nenhum estilo cortar e garantida sincronização real via `GetWindowRect` + `set_position` + `SetWindowPos(SWP_ASYNCWINDOWPOS)`.
- **Fim de travamento/deadlock ao ativar o Overlay em outros PCs:** `set_config` e `set_overlay_preview` agora executam de forma assíncrona fora da UI thread (eliminando deadlock documentado do WebView2 ao criar janela secundária em comandos síncronos no Windows), além de proteção contra `NaN` na ordenação de frametimes em `capture.rs`.

### Novidades
- **Sistema de Logs Locais Rotativos + Captura de Crashes (`%LOCALAPPDATA%\VONRYX\logs\vonryx.log`):** grava boot, diagnóstico, jogos, captura, overlay, updater, panics Rust (com backtrace) e erros da interface (`ErrorBoundary` + `window.onerror`) com rotação automática em 2 MB (até 3 arquivos) e botões **Copiar logs** e **Abrir pasta de logs** direto em **Ajustes**.
- **Versionamento por Builds na série `v0.3`:** a interface agora exibe **`v0.3 · Build 1`** (`0.3.1`), mantendo a versão principal limpa e reservando mudanças de minor (`0.4`, `0.5`) apenas para grandes ciclos de novidades.

---

## [0.3.0] - 2026-12-02

### Novidades
- **Card PNG Compartilhável em 1 Clique (`Compartilhar card`):** gera uma imagem 1200×675 no tema ativo do app com capa/título do jogo, hardware detectado (CPU/GPU/RAM), métricas de FPS in-game (Médio, 1% Low, Mín–Máx, Frametime), linha do tempo neon e comparativo automático `Antes → Depois` com delta de ganho — copia direto para a área de transferência do Windows (`Ctrl+V` no WhatsApp/Discord) e salva o PNG em `%LOCALAPPDATA%\VONRYX\cards\`.
- **Fluxo Automático `Antes → Otimizar → Depois`:** ao aplicar qualquer perfil no Otimizador por Jogo, o VONRYX rotula automaticamente sua sessão anterior sem rótulo como `Antes` e agenda a próxima sessão medida daquele jogo para ser salva automaticamente como `Depois · <Perfil>`, montando o comparativo no app, no Card PNG e no Showcase sem precisar renomear nada.
- **+7 Novos Perfis Dedicados no Otimizador por Jogo (total: 21 perfis + Unreal Engine genérico):** adicionados *Counter-Strike 2* (`cs2_video.txt`), *Valorant* (`GameUserSettings.ini`), *Fortnite* (`GameUserSettings.ini`), *Red Dead Redemption 2* (`system.xml`), *Cyberpunk 2077* (`UserSettings.json`), *Elden Ring* (`GraphicsConfig.xml`) e *Call of Duty / Warzone* (`options.4.cod24.cst` / `cod23` / `cod22`), com 3 novos parsers nativos (`ValveKv`, `XmlTextTag`, `JsonCyberpunk`), todos conscientes de hardware/iGPU e com backup byte-a-byte.
- **Landing Page Oficial no GitHub Pages (`docs/index.html`):** página oficial de apresentação e download com link dinâmico da última release no GitHub, alternância animada 600ms entre os temas **★ Roxo & Laranja** e **Vermelho & Ciano**, prévia interativa dos 5 estilos de overlay e guia transparente sobre SmartScreen/SignPath.
- **Brand Kit Visual Animado (Swiss Bento Board):** seção interativa ao vivo no `docs/design-lab/brand-kit.html` com hero neon pulsante, símbolo Monolith V em rotação 3D, clear-space animado, padrão infinito, morfismo tipográfico `Aa`, mockup Tiny Workers flutuante, ícones em sequência e acordeão de paleta com cópia HEX em 1 clique.

---

## [0.2.2] - 2026-12-02

### Melhorias
- **Instalador Windows com identidade visual oficial VONRYX:** ícone nativo DIB 32-bit no executável de instalação/desinstalação e na barra de título da janela, novo cabeçalho (`header.bmp`) e arte lateral (`sidebar.bmp`) na paleta Violeta-Obsidiana + Roxo & Laranja.
- **Publicação direta de releases no CI/CD:** novas tags agora publicam automaticamente sem etapa manual de rascunho.

---

## [0.2.1] - 2026-12-02

### Melhorias
- **Atualização 100% automática e silenciosa:** o VONRYX agora aplica atualizações verificadas (Ed25519) automaticamente em segundo plano (`installMode: "quiet"` `/S /UPDATE /R`) e reinicia sozinho sem exigir clique.
- **Proteção durante partidas:** se uma atualização chegar enquanto um jogo estiver sendo medido, a instalação aguarda o encerramento da sessão e aplica automaticamente logo após salvar os dados de FPS.
- **Feedback visual na barra de título e em Ajustes:** exibe o aviso *"Aplicando atualização vX.Y.Z automaticamente…"* durante o processo.

---

## [0.2.0] - 2026-12-01

### Novidades
- **Atualizações automáticas com assinatura Ed25519:** verificação silenciosa em segundo plano (respeitando intervalo mínimo de 6 horas e nunca durante jogos), download automático e aviso discreto para apenas reiniciar e concluir a instalação.
- **Identidade visual com dois temas:** novo tema oficial **Roxo & Laranja** (`★ Oficial`) e opção **Vermelho & Ciano** (`Clássico`) em **Ajustes → Tema do aplicativo**, aplicados ao app, splash, overlay em jogo e página Showcase.
- **Abrir jogo direto pelo VONRYX:** botões **Jogar** (abre sem medir) e **Jogar e medir** (abre já com telemetria e overlay, ou anexa imediatamente se o jogo já estiver aberto) dentro dos detalhes de cada jogo, com suporte a Steam, Epic, Ubisoft, GOG, Xbox, EA, Battle.net, Rockstar e jogos manuais.
- **Métricas de FPS in-game reais (Médio, Mínimo e Máximo):** filtro automático de picos de telas de carregamento e menus 2D, novos cards de **FPS médio in-game**, **FPS mínimo in-game** e **FPS máximo in-game**, e botão no gráfico para alternar entre **Só in-game (sem menus)** e **Sessão completa**.
- **Otimizador inteligente por hardware (iGPU / pouca VRAM):** detecção automática de GPUs integradas ou com pouca VRAM, recomendações de escala de resolução (720p/900p) quando o FPS médio está abaixo de 35 e perfis seguros específicos para *The Witcher 3: Wild Hunt*, *GTA V* e títulos Unreal Engine.

### Correções
- **Overlay com FPS ao vivo sem precisar rodar como Admin:** corrigido o lock exclusivo do `--output_file` do PresentMon no modo não-elevado usando streaming compartilhado (`FileShare.ReadWrite`) e encerramento limpo da sessão ETW sem deixar `presentmon.exe` órfão.
- **Fim do "overlay fantasma" e overlay preso na tela:** removido `filter: drop-shadow` que causava rastro no WebView2 transparente, bloqueada a renderização da prévia simulada durante capturas reais e garantido `ShowWindow(SW_HIDE)` ao desativar ou recolher para a bandeja.
- **Correção de câmera lenta em *The Witcher 3* em GPUs Intel/iGPU:** desativação segura de Frame Generation / Anti-Lag incompatíveis, correção de `[Engine] LimitFPS` e enum oficial de `[PostProcess] AAMode` (FSR 2 / XeSS / DLSS).

---

## [0.1.0] - 2026-11-30

### Release Inicial
- **Diagnóstico completo do PC com Score VONRYX (0–100):** auditoria de GPU, Resizable BAR / SAM, driver de vídeo, HAGS, taxa de atualização do monitor, RAM (XMP/DOCP e Dual Channel), armazenamento SSD/HDD, Game DVR, Game Mode e plano de energia.
- **Ajustes seguros do Windows com backup e reversão em 1 clique.**
- **Detecção automática da biblioteca de jogos** (Steam, Epic, GOG, Ubisoft, Xbox, EA, Battle.net, Rockstar e executáveis manuais) com capas e metadados automáticos.
- **Telemetria real de frames via Intel PresentMon 2.6.0** (100% anti-cheat safe, sem injeção de DLL), com fallback automático para GPU/CPU/VRAM em jogos com anti-cheat kernel-level.
- **Overlay transparente click-through** com 5 estilos visuais (`01` a `05`) e atalhos globais (`Alt+Shift+O` e `Alt+Shift+P`).
- **Gerador de página Showcase HTML interativa** com gráficos, diagnóstico do PC e comparativo entre sessões.
