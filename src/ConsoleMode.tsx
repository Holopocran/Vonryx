import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, Game, Session } from "./api";
import { ConsoleNavIcons, PadGlyph, PadSilhouette, StoreGlyph } from "./ConsoleIcons";
import { MonolithMark } from "./MonolithMark";
import {
  GamepadAction,
  PadPreference,
  readPadPreference,
  useGamepadNav,
  writePadPreference,
} from "./useGamepadNav";

type ConsoleTab = "home" | "library" | "favs" | "emus" | "search";
type GuideTab = "quick" | "pad" | "system";

const TABS: { id: ConsoleTab; label: string }[] = [
  { id: "home", label: "Início" },
  { id: "library", label: "Biblioteca" },
  { id: "favs", label: "Favoritos" },
  { id: "emus", label: "Emuladores" },
  { id: "search", label: "Buscar" },
];

const EMU_RE =
  /\((rpcs3|shadps4|pcsx2|cemu|ppsspp|dolphin|duckstation|xenia|yuzu|ryujinx|eden|citron|sudachi)\)/i;

function isEmulatorGame(g: Game): boolean {
  const l = g.launcher || "";
  return (
    EMU_RE.test(l) ||
    l.startsWith("PS1") ||
    l.startsWith("PS2") ||
    l.startsWith("PS3") ||
    l.startsWith("PS4") ||
    l.startsWith("PSP") ||
    l.startsWith("Switch") ||
    l.startsWith("Wii") ||
    l.startsWith("GC/") ||
    l.startsWith("Xbox 360")
  );
}

function formatHours(mins?: number): string | null {
  if (!mins || mins < 15) return null;
  if (mins < 60) return `${mins} min jogados`;
  const h = Math.round((mins / 60) * 10) / 10;
  return `${String(h).replace(".", ",")}h jogadas`;
}

export function ConsoleMode({
  games,
  setGames,
  sessions,
  favIds,
  hiddenIds,
  userName,
  onToggleFav,
  notify,
  onExitConsole,
}: {
  games: Game[];
  setGames: (g: Game[]) => void;
  sessions: Session[];
  favIds: Set<string>;
  hiddenIds: Set<string>;
  userName: string;
  onToggleFav: (id: string) => void;
  notify: (msg: string, err?: boolean) => void;
  onExitConsole: () => void;
}) {
  const [tabIdx, setTabIdx] = useState(0);
  const [focusIdx, setFocusIdx] = useState(0);
  const [storeFilter, setStoreFilter] = useState<string>("Todas");
  const [searchQuery, setSearchQuery] = useState("");
  const [padPref, setPadPref] = useState<PadPreference>(() => readPadPreference());
  const [guideOpen, setGuideOpen] = useState(false);
  const [guideTab, setGuideTab] = useState<GuideTab>("quick");
  const [cardGameId, setCardGameId] = useState<string | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [syncing, setSyncing] = useState(false);
  const [clock, setClock] = useState(() =>
    new Date().toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })
  );

  const gridRef = useRef<HTMLDivElement | null>(null);
  const stripRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    const id = window.setInterval(() => {
      setClock(new Date().toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" }));
    }, 15_000);
    return () => window.clearInterval(id);
  }, []);

  const visibleBase = useMemo(() => {
    return games.filter((g) => !hiddenIds.has(g.id));
  }, [games, hiddenIds]);

  // Ordena recentes por última sessão salva, depois instalados, depois tempo de jogo
  const recentOrder = useMemo(() => {
    const lastSeen = new Map<string, number>();
    for (const s of sessions) {
      const ts = Date.parse(s.started_at || s.ended_at || "") || 0;
      const prev = lastSeen.get(s.game_id) ?? 0;
      if (ts > prev) lastSeen.set(s.game_id, ts);
    }
    return [...visibleBase]
      .filter((g) => g.installed !== false)
      .sort((a, b) => {
        const sa = lastSeen.get(a.id) ?? 0;
        const sb = lastSeen.get(b.id) ?? 0;
        if (sb !== sa) return sb - sa;
        const fa = favIds.has(a.id) ? 1 : 0;
        const fb = favIds.has(b.id) ? 1 : 0;
        if (fb !== fa) return fb - fa;
        return (b.playtime_mins ?? 0) - (a.playtime_mins ?? 0) || a.name.localeCompare(b.name, "pt-BR");
      });
  }, [visibleBase, sessions, favIds]);

  const storeOptions = useMemo(() => {
    const counts = new Map<string, number>();
    for (const g of visibleBase) {
      const l = g.launcher || "Outros";
      counts.set(l, (counts.get(l) ?? 0) + 1);
    }
    const sorted = [...counts.entries()]
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0], "pt-BR"))
      .map(([name]) => name);
    return ["Todas", ...sorted];
  }, [visibleBase]);

  const activeTab = TABS[tabIdx]?.id ?? "home";

  const list = useMemo(() => {
    if (activeTab === "home") {
      const base = recentOrder.length > 0 ? recentOrder : visibleBase;
      return base.slice(0, 18);
    }
    let items = [...visibleBase].sort((a, b) => {
      const ia = a.installed !== false ? 1 : 0;
      const ib = b.installed !== false ? 1 : 0;
      if (ib !== ia) return ib - ia;
      return a.name.localeCompare(b.name, "pt-BR");
    });
    if (activeTab === "favs") {
      items = items.filter((g) => favIds.has(g.id));
    } else if (activeTab === "emus") {
      items = items.filter(isEmulatorGame);
    } else if (activeTab === "library" && storeFilter !== "Todas") {
      items = items.filter((g) => g.launcher === storeFilter);
    } else if (activeTab === "search") {
      const q = searchQuery.trim().toLowerCase();
      if (q) {
        items = items.filter(
          (g) =>
            g.name.toLowerCase().includes(q) ||
            g.launcher.toLowerCase().includes(q) ||
            (g.developer || "").toLowerCase().includes(q) ||
            (g.genres || []).some((gn) => gn.toLowerCase().includes(q))
        );
      }
    }
    return items;
  }, [activeTab, recentOrder, visibleBase, favIds, storeFilter, searchQuery]);

  useEffect(() => {
    setFocusIdx((prev) => (list.length === 0 ? 0 : Math.min(prev, list.length - 1)));
  }, [list.length]);

  const focusedGame = list[focusIdx] ?? null;
  const cardGame = useMemo(
    () => (cardGameId ? visibleBase.find((g) => g.id === cardGameId) ?? null : null),
    [cardGameId, visibleBase]
  );

  // Mantém o tile focado visível tanto na faixa horizontal quanto na grade
  useEffect(() => {
    const container = activeTab === "home" ? stripRef.current : gridRef.current;
    if (!container) return;
    const el = container.querySelector<HTMLElement>(`[data-cm-idx="${focusIdx}"]`);
    if (el) {
      el.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "smooth" });
    }
  }, [focusIdx, activeTab]);

  const launchOrInstall = useCallback(
    async (g: Game) => {
      if (busyAction) return;
      const installed = g.installed !== false;
      setBusyAction(g.id);
      try {
        if (installed) {
          const res = await api.launchGame(g.id, false);
          notify(`Abrindo ${res.game_name}…`);
        } else {
          const name = await api.installGame(g.id);
          notify(`Abrindo instalador de ${name} em ${g.launcher}`);
        }
      } catch (e) {
        notify(String(e), true);
      } finally {
        setBusyAction(null);
      }
    },
    [busyAction, notify]
  );

  const runSync = useCallback(async () => {
    if (syncing) return;
    setSyncing(true);
    try {
      const updated = await api.syncLibraries();
      setGames(updated);
      notify(`Biblioteca sincronizada · ${updated.length} jogos`);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setSyncing(false);
    }
  }, [syncing, setGames, notify]);

  const getGridCols = useCallback(() => {
    const el = gridRef.current;
    if (!el) return 4;
    const w = el.clientWidth;
    if (w >= 1450) return 6;
    if (w >= 1120) return 5;
    if (w >= 820) return 4;
    if (w >= 540) return 3;
    return 2;
  }, []);

  const handlePadAction = useCallback(
    (action: GamepadAction) => {
      if (action === "GUIDE") {
        setCardGameId(null);
        setGuideOpen((v) => !v);
        return;
      }

      if (action === "BACK") {
        if (cardGameId) {
          setCardGameId(null);
          return;
        }
        if (guideOpen) {
          setGuideOpen(false);
          return;
        }
        if (tabIdx !== 0) {
          setTabIdx(0);
          setFocusIdx(0);
          return;
        }
        onExitConsole();
        return;
      }

      if (guideOpen || cardGameId) {
        if (cardGame && action === "ACCEPT") {
          void launchOrInstall(cardGame);
        } else if (cardGame && action === "FAV") {
          onToggleFav(cardGame.id);
        }
        return;
      }

      if (action === "LB") {
        setTabIdx((i) => (i - 1 + TABS.length) % TABS.length);
        setFocusIdx(0);
        return;
      }
      if (action === "RB") {
        setTabIdx((i) => (i + 1) % TABS.length);
        setFocusIdx(0);
        return;
      }

      if (list.length === 0) return;

      if (action === "RIGHT") {
        setFocusIdx((i) => (i + 1) % list.length);
      } else if (action === "LEFT") {
        setFocusIdx((i) => (i - 1 + list.length) % list.length);
      } else if (action === "DOWN") {
        if (activeTab === "home") {
          setTabIdx(1);
          setFocusIdx(0);
        } else {
          const cols = getGridCols();
          setFocusIdx((i) => Math.min(list.length - 1, i + cols));
        }
      } else if (action === "UP") {
        if (activeTab === "home") return;
        const cols = getGridCols();
        setFocusIdx((i) => Math.max(0, i - cols));
      } else if (action === "ACCEPT" && focusedGame) {
        void launchOrInstall(focusedGame);
      } else if (action === "CARD" && focusedGame) {
        setCardGameId(focusedGame.id);
      } else if (action === "FAV" && focusedGame) {
        onToggleFav(focusedGame.id);
      }
    },
    [
      cardGameId,
      cardGame,
      guideOpen,
      tabIdx,
      activeTab,
      list.length,
      focusedGame,
      getGridCols,
      launchOrInstall,
      onToggleFav,
      onExitConsole,
    ]
  );

  const padState = useGamepadNav(true, padPref, handlePadAction);
  const padKind = padState.effectiveKind;

  const updatePadPref = (next: PadPreference) => {
    setPadPref(next);
    writePadPreference(next);
  };

  // Navegação por teclado espelhando o controle dentro do Modo Console
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const inInput = document.activeElement === searchInputRef.current;
      if (inInput && e.key !== "Escape" && e.key !== "Enter") return;

      if (e.key === "ArrowRight") {
        e.preventDefault();
        handlePadAction("RIGHT");
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        handlePadAction("LEFT");
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        handlePadAction("DOWN");
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        handlePadAction("UP");
      } else if (e.key === "Enter" && !inInput) {
        e.preventDefault();
        handlePadAction("ACCEPT");
      } else if (e.key === "Escape") {
        e.preventDefault();
        handlePadAction("BACK");
      } else if (e.key === "q" || e.key === "Q") {
        handlePadAction("LB");
      } else if (e.key === "e" || e.key === "E") {
        handlePadAction("RB");
      } else if (e.key === "c" || e.key === "C") {
        handlePadAction("CARD");
      } else if (e.key === "f" || e.key === "F") {
        handlePadAction("FAV");
      } else if (e.key === "m" || e.key === "M") {
        handlePadAction("GUIDE");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [handlePadAction]);

  const bgArt = focusedGame?.hero_url || focusedGame?.cover_url || null;
  const focusedHours = formatHours(focusedGame?.playtime_mins);

  return (
    <div className="cm-root" role="region" aria-label="Modo Console VONRYX">
      {/* Arte hero em tela cheia respirando atrás da UI */}
      <div
        className="cm-wallpaper"
        style={bgArt ? { backgroundImage: `url("${bgArt}")` } : undefined}
      />
      <div className="cm-scrim" />

      {/* Topo Flutuante Único (sem barra secundária nem telemetria) */}
      <header className="cm-top">
        <button
          type="button"
          className="cm-pill cm-profile"
          onClick={() => setGuideOpen((v) => !v)}
          title="Abrir Guide do Console (M / PS / Xbox)"
        >
          <MonolithMark size={18} mode="static" />
          <span>{userName.trim() || "Jogador"}</span>
          <PadGlyph kind={padKind} role="guide" size={18} />
        </button>

        <nav className="cm-pill cm-nav" aria-label="Abas do Modo Console">
          <span className="cm-nav-hint">
            <PadGlyph kind={padKind} role="lb" size={18} />
          </span>
          {TABS.map((t, idx) => (
            <button
              key={t.id}
              type="button"
              className={`cm-tab ${idx === tabIdx ? "on" : ""}`}
              onClick={() => {
                setTabIdx(idx);
                setFocusIdx(0);
              }}
            >
              {t.label}
            </button>
          ))}
          <span className="cm-nav-hint">
            <PadGlyph kind={padKind} role="rb" size={18} />
          </span>
        </nav>

        <div className="cm-top-right">
          <button
            type="button"
            className="cm-pill cm-pad-pill"
            onClick={() => {
              setGuideTab("pad");
              setGuideOpen(true);
            }}
            title="Controle conectado e padrão de botões"
          >
            <i className={`cm-dot ${padState.connected ? "on" : ""}`} />
            <PadSilhouette kind={padKind} size={15} />
            <span>
              {padState.connected
                ? padState.count > 1
                  ? `${padState.deviceName} (+${padState.count - 1})`
                  : padState.deviceName
                : padKind === "ps5"
                  ? "DualSense"
                  : padKind === "switch"
                    ? "Switch"
                    : "Xbox"}
            </span>
          </button>
          <span className="cm-pill cm-clock">{clock}</span>
        </div>
      </header>

      {/* Conteúdo Principal */}
      <main className="cm-stage">
        {activeTab === "home" ? (
          <div className="cm-home">
            {focusedGame ? (
              <div className="cm-hero-info">
                <div className="cm-hero-meta">
                  <span className="cm-store-badge">
                    <StoreGlyph launcher={focusedGame.launcher} size={13} />
                    <span>{focusedGame.launcher}</span>
                  </span>
                  {focusedGame.developer && <span>{focusedGame.developer}</span>}
                  {focusedGame.release_year && <span>{focusedGame.release_year}</span>}
                  {focusedHours && <span>{focusedHours}</span>}
                </div>
                <h1 className="cm-hero-title">{focusedGame.name}</h1>
                <div className="cm-hero-actions">
                  <button
                    type="button"
                    className="cm-btn-pri"
                    disabled={busyAction === focusedGame.id}
                    onClick={() => void launchOrInstall(focusedGame)}
                  >
                    <PadGlyph kind={padKind} role="accept" size={20} />
                    <span>
                      {busyAction === focusedGame.id
                        ? "Abrindo…"
                        : focusedGame.installed !== false
                          ? "Jogar"
                          : "Instalar"}
                    </span>
                  </button>
                  <button
                    type="button"
                    className="cm-btn-sec"
                    onClick={() => setCardGameId(focusedGame.id)}
                  >
                    <PadGlyph kind={padKind} role="card" size={20} />
                    <span>GameCard</span>
                  </button>
                </div>
              </div>
            ) : (
              <div className="cm-empty">
                <h2>Nenhum jogo encontrado</h2>
                <p>Sincronize suas lojas pelo Guide para carregar sua biblioteca.</p>
              </div>
            )}

            {list.length > 0 && (
              <div className="cm-strip" ref={stripRef}>
                {list.map((g, idx) => {
                  const active = idx === focusIdx;
                  const lead = idx === 0;
                  const art = g.cover_url || g.hero_url;
                  const isFav = favIds.has(g.id);
                  return (
                    <button
                      key={g.id}
                      type="button"
                      data-cm-idx={idx}
                      className={`cm-tile ${lead ? "lead" : ""} ${active ? "focus" : ""}`}
                      onClick={() => {
                        if (focusIdx === idx) void launchOrInstall(g);
                        else setFocusIdx(idx);
                      }}
                    >
                      {art ? (
                        <img src={art} alt={g.name} loading="lazy" />
                      ) : (
                        <div className="cm-tile-fallback">
                          <MonolithMark size={30} mode="static" />
                        </div>
                      )}
                      <div className="cm-tile-shade" />
                      <span className="cm-tile-store" title={g.launcher}>
                        <StoreGlyph launcher={g.launcher} size={12} />
                      </span>
                      {isFav && <span className="cm-tile-fav" aria-label="Favorito">★</span>}
                      <span className="cm-tile-name">{g.name}</span>
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        ) : (
          <div className="cm-subview">
            {activeTab === "library" && (
              <div className="cm-filter-strip">
                {storeOptions.map((st) => (
                  <button
                    key={st}
                    type="button"
                    className={`cm-fchip ${storeFilter === st ? "on" : ""}`}
                    onClick={() => {
                      setStoreFilter(st);
                      setFocusIdx(0);
                    }}
                  >
                    {st}
                  </button>
                ))}
              </div>
            )}

            {activeTab === "search" && (
              <div className="cm-search-bar">
                {ConsoleNavIcons.search}
                <input
                  ref={searchInputRef}
                  type="text"
                  value={searchQuery}
                  onChange={(e) => {
                    setSearchQuery(e.target.value);
                    setFocusIdx(0);
                  }}
                  placeholder="Buscar por nome, loja, estúdio ou gênero…"
                />
              </div>
            )}

            {list.length > 0 ? (
              <div className="cm-grid" ref={gridRef}>
                {list.map((g, idx) => {
                  const active = idx === focusIdx;
                  const art = g.cover_url || g.hero_url;
                  const isFav = favIds.has(g.id);
                  const uninst = g.installed === false;
                  return (
                    <button
                      key={g.id}
                      type="button"
                      data-cm-idx={idx}
                      className={`cm-grid-card ${active ? "focus" : ""} ${uninst ? "uninst" : ""}`}
                      onClick={() => {
                        if (focusIdx === idx) void launchOrInstall(g);
                        else setFocusIdx(idx);
                      }}
                    >
                      <div className="cm-grid-art">
                        {art ? (
                          <img src={art} alt={g.name} loading="lazy" />
                        ) : (
                          <div className="cm-tile-fallback">
                            <MonolithMark size={28} mode="static" />
                          </div>
                        )}
                        <span className="cm-tile-store">
                          <StoreGlyph launcher={g.launcher} size={12} />
                        </span>
                        {isFav && <span className="cm-tile-fav">★</span>}
                      </div>
                      <div className="cm-grid-meta">
                        <b>{g.name}</b>
                        <small>{g.launcher}</small>
                      </div>
                    </button>
                  );
                })}
              </div>
            ) : (
              <div className="cm-empty">
                <h2>Nenhum jogo nesta seção</h2>
                <p>Use os gatilhos para trocar de aba ou ajuste o filtro.</p>
              </div>
            )}
          </div>
        )}
      </main>

      {/* Rodapé Único de Prompts */}
      <footer className="cm-footer">
        <div className="cm-prompts">
          <span>
            <PadGlyph kind={padKind} role="accept" size={18} />
            {focusedGame?.installed === false ? "Instalar" : "Jogar"}
          </span>
          <span>
            <PadGlyph kind={padKind} role="card" size={18} />
            GameCard
          </span>
          <span>
            <PadGlyph kind={padKind} role="fav" size={18} />
            Favoritar
          </span>
          <span>
            <PadGlyph kind={padKind} role="back" size={18} />
            {activeTab === "home" ? "Modo Desktop" : "Voltar"}
          </span>
          <span>
            <PadGlyph kind={padKind} role="guide" size={18} />
            Guide
          </span>
        </div>
        <span className="cm-footer-tag">VONRYX Console</span>
      </footer>

      {/* Guide Flutuante Lateral (estilo Xbox Series 4K Concept) */}
      {guideOpen && (
        <div className="cm-overlay" onClick={() => setGuideOpen(false)}>
          <aside className="cm-guide" onClick={(e) => e.stopPropagation()}>
            <div className="cm-guide-tabs">
              <button
                type="button"
                className={guideTab === "quick" ? "on" : ""}
                onClick={() => setGuideTab("quick")}
              >
                Salto Rápido
              </button>
              <button
                type="button"
                className={guideTab === "pad" ? "on" : ""}
                onClick={() => setGuideTab("pad")}
              >
                Controle
              </button>
              <button
                type="button"
                className={guideTab === "system" ? "on" : ""}
                onClick={() => setGuideTab("system")}
              >
                Sistema
              </button>
            </div>

            <div className="cm-guide-body">
              {guideTab === "quick" && (
                <div className="cm-guide-list">
                  {recentOrder.slice(0, 5).map((g) => (
                    <button
                      key={g.id}
                      type="button"
                      className="cm-guide-item"
                      onClick={() => {
                        setGuideOpen(false);
                        void launchOrInstall(g);
                      }}
                    >
                      <span className="cm-guide-name">{g.name}</span>
                      <span className="cm-guide-sub">{g.launcher}</span>
                    </button>
                  ))}
                  {recentOrder.length === 0 && (
                    <p className="cm-guide-muted">Nenhum jogo instalado detectado.</p>
                  )}
                </div>
              )}

              {guideTab === "pad" && (
                <div className="cm-guide-list">
                  <p className="cm-guide-muted">
                    {padState.connected
                      ? `Detectado: ${padState.deviceName}`
                      : "Nenhum joystick ativo — mova o analógico ou aperte um botão."}
                  </p>
                  {(
                    [
                      ["auto", "Automático (detecta PS5 / Xbox / Switch)"],
                      ["ps5", "PlayStation DualSense (✕ ○ □ △)"],
                      ["xbox", "Xbox Series (A B X Y)"],
                      ["switch", "Nintendo Switch / Genérico"],
                    ] as const
                  ).map(([id, label]) => (
                    <button
                      key={id}
                      type="button"
                      className={`cm-guide-item ${padPref === id ? "on" : ""}`}
                      onClick={() => updatePadPref(id)}
                    >
                      <span>{label}</span>
                    </button>
                  ))}
                </div>
              )}

              {guideTab === "system" && (
                <div className="cm-guide-list">
                  <button
                    type="button"
                    className="cm-guide-item"
                    disabled={syncing}
                    onClick={() => void runSync()}
                  >
                    <span>{syncing ? "Sincronizando bibliotecas…" : "Sincronizar Lojas e Emuladores"}</span>
                  </button>
                  <button
                    type="button"
                    className="cm-guide-item primary"
                    onClick={() => {
                      setGuideOpen(false);
                      onExitConsole();
                    }}
                  >
                    <span>Voltar ao VONRYX Desktop</span>
                  </button>
                </div>
              )}
            </div>

            <div className="cm-guide-foot">
              <span>VONRYX Guide</span>
              <button type="button" className="cm-btn-xs" onClick={() => setGuideOpen(false)}>
                Fechar
              </button>
            </div>
          </aside>
        </div>
      )}

      {/* GameCard Modal Limpo (sem telemetria) */}
      {cardGame && (
        <div className="cm-overlay center" onClick={() => setCardGameId(null)}>
          <div className="cm-card-modal" onClick={(e) => e.stopPropagation()}>
            <div
              className="cm-card-banner"
              style={
                cardGame.hero_url || cardGame.cover_url
                  ? { backgroundImage: `url("${cardGame.hero_url || cardGame.cover_url}")` }
                  : undefined
              }
            >
              <div className="cm-card-banner-scrim" />
              <div className="cm-card-banner-txt">
                <span className="cm-store-badge">
                  <StoreGlyph launcher={cardGame.launcher} size={13} />
                  <span>{cardGame.launcher}</span>
                </span>
                <h2>{cardGame.name}</h2>
              </div>
            </div>

            <div className="cm-card-body">
              <div className="cm-card-facts">
                {cardGame.developer && (
                  <span>
                    Estúdio: <b>{cardGame.developer}</b>
                  </span>
                )}
                {cardGame.release_year && (
                  <span>
                    Ano: <b>{cardGame.release_year}</b>
                  </span>
                )}
                {formatHours(cardGame.playtime_mins) && (
                  <span>
                    Tempo: <b>{formatHours(cardGame.playtime_mins)}</b>
                  </span>
                )}
              </div>

              {cardGame.genres && cardGame.genres.length > 0 && (
                <div className="cm-card-genres">
                  {cardGame.genres.slice(0, 5).map((gn) => (
                    <span key={gn}>{gn}</span>
                  ))}
                </div>
              )}

              <div className="cm-card-actions">
                <button
                  type="button"
                  className="cm-btn-pri"
                  disabled={busyAction === cardGame.id}
                  onClick={() => void launchOrInstall(cardGame)}
                >
                  <PadGlyph kind={padKind} role="accept" size={18} />
                  <span>{cardGame.installed !== false ? "Jogar Agora" : "Instalar"}</span>
                </button>
                <button
                  type="button"
                  className="cm-btn-sec"
                  onClick={() => onToggleFav(cardGame.id)}
                >
                  {ConsoleNavIcons.star(favIds.has(cardGame.id))}
                  <span>{favIds.has(cardGame.id) ? "Favorito" : "Favoritar"}</span>
                </button>
                {cardGame.installed !== false && (
                  <button
                    type="button"
                    className="cm-btn-sec"
                    onClick={() => void api.openGameFolder(cardGame.id).catch((e) => notify(String(e), true))}
                  >
                    Pasta
                  </button>
                )}
                <button
                  type="button"
                  className="cm-btn-sec cm-ml-auto"
                  onClick={() => setCardGameId(null)}
                >
                  Fechar
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
