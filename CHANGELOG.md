# Changelog — VONRYX

Todas as mudanças relevantes de cada versão do **VONRYX**.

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
