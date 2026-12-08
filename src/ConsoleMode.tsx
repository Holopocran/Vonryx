import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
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
type ArtFitMode = "fill" | "contain-tall" | "contain-wide";

const TABS: { id: ConsoleTab; label: string }[] = [
  { id: "home", label: "Início" },
  { id: "library", label: "Biblioteca" },
  { id: "favs", label: "Favoritos" },
  { id: "emus", label: "Emuladores" },
  { id: "search", label: "Buscar" },
];

const GUIDE_TABS: { id: GuideTab; label: string }[] = [
  { id: "quick", label: "Salto Rápido" },
  { id: "pad", label: "Controle" },
  { id: "system", label: "Sistema" },
];

const PAD_PREFS: { id: PadPreference; label: string }[] = [
  { id: "auto", label: "Automático (detecta PS5 / Xbox / Switch)" },
  { id: "ps5", label: "PlayStation DualSense (✕ ○ □ △)" },
  { id: "xbox", label: "Xbox Series (A B X Y)" },
  { id: "switch", label: "Nintendo Switch / Genérico" },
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

// Cache leve da proporção natural das capas/banners para enquadramento instantâneo sem layout shift
const artRatioCache = new Map<string, number>();

/**
 * Enquadramento inteligente de capas e banners dentro dos quadrados (1:1) e cards (2:3):
 * - Imagens que casam com a proporção do quadro preenchem de ponta a ponta (cover).
 * - Banners largos ou capas verticais dentro de quadrados usam `object-fit: contain`
 *   sobre fundo ambiente suavizado da própria arte — cabem 100% no quadrado sem cortar logo nem criar faixas pretas.
 * - Fallback automático cover_url -> hero_url -> MonolithMark em caso de erro de rede.
 */
const ConsoleArt = memo(function ConsoleArt({
  coverUrl,
  heroUrl,
  alt,
  frame,
  fallbackSize = 28,
}: {
  coverUrl?: string | null;
  heroUrl?: string | null;
  alt: string;
  frame: "square" | "portrait";
  fallbackSize?: number;
}) {
  const candidates = useMemo(() => {
    const out: string[] = [];
    if (coverUrl) out.push(coverUrl);
    if (heroUrl && heroUrl !== coverUrl) out.push(heroUrl);
    return out;
  }, [coverUrl, heroUrl]);

  const [candIdx, setCandIdx] = useState(0);
  const src = candidates[candIdx] ?? null;

  const computeFit = useCallback(
    (ratio: number | undefined): ArtFitMode => {
      if (!ratio || !Number.isFinite(ratio)) {
        return frame === "square" ? "contain-tall" : "fill";
      }
      if (frame === "square") {
        if (ratio >= 0.84 && ratio <= 1.22) return "fill";
        return ratio > 1.22 ? "contain-wide" : "contain-tall";
      }
      // Portrait 2:3
      return ratio <= 0.88 ? "fill" : "contain-wide";
    },
    [frame]
  );

  const [fit, setFit] = useState<ArtFitMode>(() => computeFit(src ? artRatioCache.get(src) : undefined));

  useEffect(() => {
    setCandIdx(0);
  }, [coverUrl, heroUrl]);

  useEffect(() => {
    setFit(computeFit(src ? artRatioCache.get(src) : undefined));
  }, [src, computeFit]);

  if (!src) {
    return (
      <div className="cm-tile-fallback">
        <MonolithMark size={fallbackSize} mode="static" />
      </div>
    );
  }

  const needsBackdrop = fit !== "fill";

  return (
    <div className={`cm-art-box fit-${fit}`}>
      {needsBackdrop && (
        <img className="cm-art-bg" src={src} alt="" aria-hidden="true" loading="lazy" decoding="async" />
      )}
      <img
        className="cm-art-fg"
        src={src}
        alt={alt}
        loading="lazy"
        decoding="async"
        onLoad={(e) => {
          const img = e.currentTarget;
          if (img.naturalWidth > 0 && img.naturalHeight > 0) {
            const ratio = img.naturalWidth / img.naturalHeight;
            artRatioCache.set(src, ratio);
            setFit(computeFit(ratio));
          }
        }}
        onError={() => {
          setCandIdx((i) => i + 1);
        }}
      />
    </div>
  );
});

export function ConsoleMode({
  games,
  setGames,
  sessions,
  favIds,
  hiddenIds,
  userName,
  animations = true,
  liveGameName = null,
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
  animations?: boolean;
  liveGameName?: string | null;
  onToggleFav: (id: string) => void;
  notify: (msg: string, err?: boolean) => void;
  onExitConsole: () => void;
}) {
  const [tabIdx, setTabIdx] = useState(0);
  const [focusIdx, setFocusIdx] = useState(0);
  const [focusZone, setFocusZone] = useState<"grid" | "filters">("grid");
  const [storeFilter, setStoreFilter] = useState<string>("Todas");
  const [searchQuery, setSearchQuery] = useState("");
  const [padPref, setPadPref] = useState<PadPreference>(() => readPadPreference());
  const [guideOpen, setGuideOpen] = useState(false);
  const [guideTab, setGuideTab] = useState<GuideTab>("quick");
  const [guideFocusIdx, setGuideFocusIdx] = useState(0);
  const [cardGameId, setCardGameId] = useState<string | null>(null);
  const [cardBtnIdx, setCardBtnIdx] = useState(0);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [syncing, setSyncing] = useState(false);
  const [renderLimit, setRenderLimit] = useState(72);
  const [wallBroken, setWallBroken] = useState(false);
  const [cardHeroBroken, setCardHeroBroken] = useState(false);
  const [clock, setClock] = useState(() =>
    new Date().toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })
  );

  const gridRef = useRef<HTMLDivElement | null>(null);
  const stripRef = useRef<HTMLDivElement | null>(null);
  const filterStripRef = useRef<HTMLDivElement | null>(null);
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

  // Ordena recentes por última sessão salva, depois favoritos, depois tempo de jogo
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

  // Reset de zona/limite ao trocar aba ou filtro e auto-foco na busca
  useEffect(() => {
    setFocusZone("grid");
    setRenderLimit(72);
    if (gridRef.current) gridRef.current.scrollTop = 0;
    if (activeTab === "search") {
      requestAnimationFrame(() => searchInputRef.current?.focus());
    }
  }, [activeTab, storeFilter]);

  useEffect(() => {
    setFocusIdx((prev) => (list.length === 0 ? 0 : Math.min(prev, list.length - 1)));
  }, [list.length]);

  // Expande lista progressivamente quando o foco de controle/teclado se aproxima do fim
  useEffect(() => {
    if (activeTab !== "home" && focusIdx >= renderLimit - 18 && renderLimit < list.length) {
      setRenderLimit((n) => Math.min(list.length, n + 72));
    }
  }, [focusIdx, renderLimit, list.length, activeTab]);

  const focusedGame = list[focusIdx] ?? null;
  const cardGame = useMemo(
    () => (cardGameId ? visibleBase.find((g) => g.id === cardGameId) ?? null : null),
    [cardGameId, visibleBase]
  );

  // Reset de erro do wallpaper ao trocar jogo em foco
  useEffect(() => {
    setWallBroken(false);
  }, [focusedGame?.id]);

  // Mantém o tile ou chip de filtro focado visível
  useEffect(() => {
    const behavior: ScrollBehavior = animations ? "smooth" : "auto";
    if (focusZone === "filters" && activeTab === "library") {
      const el = filterStripRef.current?.querySelector<HTMLElement>(".cm-fchip.on");
      el?.scrollIntoView({ block: "nearest", inline: "nearest", behavior });
      return;
    }
    const container = activeTab === "home" ? stripRef.current : gridRef.current;
    if (!container) return;
    const el = container.querySelector<HTMLElement>(`[data-cm-idx="${focusIdx}"]`);
    if (el) {
      el.scrollIntoView({ block: "nearest", inline: "nearest", behavior });
    }
  }, [focusIdx, focusZone, activeTab, storeFilter, animations]);

  const launchOrInstall = useCallback(
    async (g: Game, measure = false) => {
      if (busyAction) return;
      const installed = g.installed !== false;
      setBusyAction(g.id);
      try {
        if (installed) {
          const res = await api.launchGame(g.id, measure);
          notify(measure ? `Abrindo e medindo ${res.game_name}…` : `Abrindo ${res.game_name}…`);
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

  // Lê o número REAL de colunas calculado pelo CSS Grid em qualquer resolução (720p a 4K/ultrawide)
  const getGridCols = useCallback(() => {
    const el = gridRef.current;
    if (!el) return 4;
    const tpl = window.getComputedStyle(el).gridTemplateColumns;
    if (tpl && tpl !== "none") {
      const count = tpl.trim().split(/\s+/).filter(Boolean).length;
      if (count >= 1) return count;
    }
    const w = el.clientWidth;
    return Math.max(2, Math.floor((w + 18) / (176 + 18)));
  }, []);

  // Lista de ações do GameCard modal (para navegação completa com controle)
  const cardActions = useMemo(() => {
    if (!cardGame) return [] as { id: string; label: string }[];
    const inst = cardGame.installed !== false;
    const out: { id: string; label: string }[] = [
      { id: "play", label: inst ? "Jogar Agora" : "Instalar" },
    ];
    if (inst) out.push({ id: "measure", label: "Jogar + Medir" });
    out.push({ id: "fav", label: favIds.has(cardGame.id) ? "Favorito" : "Favoritar" });
    if (inst) out.push({ id: "folder", label: "Pasta" });
    out.push({ id: "close", label: "Fechar" });
    return out;
  }, [cardGame, favIds]);

  useEffect(() => {
    setCardBtnIdx(0);
    setCardHeroBroken(false);
  }, [cardGameId]);

  // Quantidade de itens na aba ativa do Guide
  const guideItemCount = useMemo(() => {
    if (guideTab === "quick") return Math.min(5, recentOrder.length);
    if (guideTab === "pad") return PAD_PREFS.length;
    return 2; // Sincronizar + Voltar ao Desktop
  }, [guideTab, recentOrder.length]);

  useEffect(() => {
    setGuideFocusIdx((prev) => (guideItemCount <= 0 ? 0 : Math.min(prev, guideItemCount - 1)));
  }, [guideTab, guideItemCount]);

  const updatePadPref = useCallback((next: PadPreference) => {
    setPadPref(next);
    writePadPreference(next);
  }, []);

  const activateGuideItem = useCallback(
    (idx: number) => {
      if (guideTab === "quick") {
        const g = recentOrder[idx];
        if (g) {
          setGuideOpen(false);
          void launchOrInstall(g, false);
        }
      } else if (guideTab === "pad") {
        const pref = PAD_PREFS[idx];
        if (pref) updatePadPref(pref.id);
      } else {
        if (idx === 0) void runSync();
        else {
          setGuideOpen(false);
          onExitConsole();
        }
      }
    },
    [guideTab, recentOrder, launchOrInstall, updatePadPref, runSync, onExitConsole]
  );

  const activateCardAction = useCallback(
    (idx: number) => {
      if (!cardGame) return;
      const act = cardActions[idx];
      if (!act) return;
      if (act.id === "play") void launchOrInstall(cardGame, false);
      else if (act.id === "measure") void launchOrInstall(cardGame, true);
      else if (act.id === "fav") onToggleFav(cardGame.id);
      else if (act.id === "folder") {
        void api.openGameFolder(cardGame.id).catch((e) => notify(String(e), true));
      } else if (act.id === "close") {
        setCardGameId(null);
      }
    },
    [cardGame, cardActions, launchOrInstall, onToggleFav, notify]
  );

  const handlePadAction = useCallback(
    (action: GamepadAction) => {
      if (action === "GUIDE") {
        setCardGameId(null);
        setGuideFocusIdx(0);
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
        if (focusZone === "filters") {
          setFocusZone("grid");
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

      // Navegação completa dentro do Guide lateral
      if (guideOpen) {
        if (action === "LB" || action === "LEFT") {
          const idx = GUIDE_TABS.findIndex((t) => t.id === guideTab);
          setGuideTab(GUIDE_TABS[(idx - 1 + GUIDE_TABS.length) % GUIDE_TABS.length].id);
          setGuideFocusIdx(0);
        } else if (action === "RB" || action === "RIGHT") {
          const idx = GUIDE_TABS.findIndex((t) => t.id === guideTab);
          setGuideTab(GUIDE_TABS[(idx + 1) % GUIDE_TABS.length].id);
          setGuideFocusIdx(0);
        } else if (action === "DOWN" && guideItemCount > 0) {
          setGuideFocusIdx((i) => (i + 1) % guideItemCount);
        } else if (action === "UP" && guideItemCount > 0) {
          setGuideFocusIdx((i) => (i - 1 + guideItemCount) % guideItemCount);
        } else if (action === "ACCEPT" && guideItemCount > 0) {
          activateGuideItem(guideFocusIdx);
        }
        return;
      }

      // Navegação completa dentro do GameCard modal
      if (cardGameId && cardGame) {
        if (action === "RIGHT" && cardActions.length > 0) {
          setCardBtnIdx((i) => (i + 1) % cardActions.length);
        } else if (action === "LEFT" && cardActions.length > 0) {
          setCardBtnIdx((i) => (i - 1 + cardActions.length) % cardActions.length);
        } else if (action === "ACCEPT") {
          activateCardAction(cardBtnIdx);
        } else if (action === "FAV") {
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

      // Navegação na faixa de filtros de loja dentro da aba Biblioteca
      if (activeTab === "library" && focusZone === "filters") {
        const curIdx = Math.max(0, storeOptions.indexOf(storeFilter));
        if (action === "RIGHT") {
          const next = storeOptions[(curIdx + 1) % storeOptions.length];
          setStoreFilter(next);
          setFocusIdx(0);
        } else if (action === "LEFT") {
          const next = storeOptions[(curIdx - 1 + storeOptions.length) % storeOptions.length];
          setStoreFilter(next);
          setFocusIdx(0);
        } else if (action === "DOWN" || action === "ACCEPT") {
          setFocusZone("grid");
        }
        return;
      }

      if (list.length === 0) {
        if (activeTab === "library" && action === "UP") setFocusZone("filters");
        else if (activeTab === "search" && action === "UP") searchInputRef.current?.focus();
        return;
      }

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
        if (focusIdx < cols) {
          if (activeTab === "library" && storeOptions.length > 1) {
            setFocusZone("filters");
          } else if (activeTab === "search") {
            searchInputRef.current?.focus();
          }
          return;
        }
        setFocusIdx((i) => Math.max(0, i - cols));
      } else if (action === "ACCEPT" && focusedGame) {
        void launchOrInstall(focusedGame, false);
      } else if (action === "CARD" && focusedGame) {
        setCardGameId(focusedGame.id);
      } else if (action === "FAV" && focusedGame) {
        onToggleFav(focusedGame.id);
      }
    },
    [
      cardGameId,
      cardGame,
      cardActions.length,
      cardBtnIdx,
      guideOpen,
      guideTab,
      guideItemCount,
      guideFocusIdx,
      tabIdx,
      activeTab,
      focusZone,
      focusIdx,
      storeOptions,
      storeFilter,
      list.length,
      focusedGame,
      getGridCols,
      activateGuideItem,
      activateCardAction,
      launchOrInstall,
      onToggleFav,
      onExitConsole,
    ]
  );

  const padState = useGamepadNav(true, padPref, handlePadAction);
  const padKind = padState.effectiveKind;

  // Navegação por teclado espelhando o controle dentro do Modo Console
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const inInput = document.activeElement === searchInputRef.current;
      if (inInput) {
        if (e.key === "Escape") {
          e.preventDefault();
          if (searchQuery) {
            setSearchQuery("");
            setFocusIdx(0);
          } else {
            searchInputRef.current?.blur();
            handlePadAction("BACK");
          }
        } else if (e.key === "ArrowDown" || e.key === "Enter") {
          e.preventDefault();
          searchInputRef.current?.blur();
          setFocusIdx(0);
        }
        return;
      }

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
      } else if (e.key === "Enter") {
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
  }, [handlePadAction, searchQuery]);

  const hasHeroWallpaper = Boolean(focusedGame?.hero_url);
  const wallpaperUrl = !wallBroken ? focusedGame?.hero_url || focusedGame?.cover_url || null : null;
  const focusedHours = formatHours(focusedGame?.playtime_mins);
  const displayedGrid = activeTab === "home" ? list : list.slice(0, renderLimit);

  return (
    <div className="cm-root" role="region" aria-label="Modo Console VONRYX">
      {/* Arte hero em tela cheia respirando atrás da UI (suavizada automaticamente quando só há capa vertical) */}
      <div className="cm-wallpaper" aria-hidden="true">
        {wallpaperUrl && (
          <img
            key={wallpaperUrl}
            src={wallpaperUrl}
            alt=""
            className={hasHeroWallpaper ? "cm-wall-img" : "cm-wall-img soft"}
            onError={() => setWallBroken(true)}
          />
        )}
      </div>
      <div className="cm-scrim" />

      {/* Topo Flutuante Único */}
      <header className="cm-top">
        <button
          type="button"
          className="cm-pill cm-profile"
          onClick={() => {
            setGuideFocusIdx(0);
            setGuideOpen((v) => !v);
          }}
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
          {liveGameName && (
            <span className="cm-pill cm-live-pill" title={`Gravando telemetria de ${liveGameName}`}>
              <i className="cm-dot live" />
              <span>{liveGameName}</span>
            </span>
          )}
          <button
            type="button"
            className="cm-pill cm-pad-pill"
            onClick={() => {
              setGuideTab("pad");
              setGuideFocusIdx(0);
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
          <button
            type="button"
            className="cm-pill cm-exit-pill"
            onClick={onExitConsole}
            title="Voltar ao VONRYX Desktop (F11)"
            aria-label="Sair do Modo Console"
          >
            {ConsoleNavIcons.exit}
            <span>Sair</span>
          </button>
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
                    onClick={() => void launchOrInstall(focusedGame, false)}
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
              <div
                className="cm-strip"
                ref={stripRef}
                onWheel={(e) => {
                  const el = stripRef.current;
                  if (!el || Math.abs(e.deltaY) <= Math.abs(e.deltaX)) return;
                  e.preventDefault();
                  el.scrollLeft += e.deltaY;
                }}
              >
                {list.map((g, idx) => {
                  const active = idx === focusIdx;
                  const lead = idx === 0;
                  const isFav = favIds.has(g.id);
                  return (
                    <button
                      key={g.id}
                      type="button"
                      data-cm-idx={idx}
                      className={`cm-tile ${lead ? "lead" : ""} ${active ? "focus" : ""}`}
                      onClick={() => {
                        if (focusIdx === idx) void launchOrInstall(g, false);
                        else setFocusIdx(idx);
                      }}
                    >
                      <ConsoleArt
                        coverUrl={g.cover_url}
                        heroUrl={g.hero_url}
                        alt={g.name}
                        frame="square"
                        fallbackSize={lead ? 34 : 28}
                      />
                      <div className="cm-tile-shade" />
                      <span className="cm-tile-store" title={g.launcher}>
                        <StoreGlyph launcher={g.launcher} size={12} />
                      </span>
                      {isFav && (
                        <span className="cm-tile-fav" aria-label="Favorito">
                          {ConsoleNavIcons.star(true)}
                        </span>
                      )}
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
              <div
                ref={filterStripRef}
                className={`cm-filter-strip${focusZone === "filters" ? " zone-active" : ""}`}
              >
                {storeOptions.map((st) => (
                  <button
                    key={st}
                    type="button"
                    className={`cm-fchip ${storeFilter === st ? "on" : ""} ${focusZone === "filters" && storeFilter === st ? "focus" : ""}`}
                    onClick={() => {
                      setStoreFilter(st);
                      setFocusIdx(0);
                      setFocusZone("grid");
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
                {searchQuery && (
                  <button
                    type="button"
                    className="cm-search-clear"
                    aria-label="Limpar busca"
                    onClick={() => {
                      setSearchQuery("");
                      setFocusIdx(0);
                      searchInputRef.current?.focus();
                    }}
                  >
                    {ConsoleNavIcons.close}
                  </button>
                )}
              </div>
            )}

            {list.length > 0 ? (
              <div
                className="cm-grid"
                ref={gridRef}
                onScroll={(e) => {
                  const el = e.currentTarget;
                  if (
                    renderLimit < list.length &&
                    el.scrollTop + el.clientHeight >= el.scrollHeight - 420
                  ) {
                    setRenderLimit((n) => Math.min(list.length, n + 72));
                  }
                }}
              >
                {displayedGrid.map((g, idx) => {
                  const active = focusZone === "grid" && idx === focusIdx;
                  const isFav = favIds.has(g.id);
                  const uninst = g.installed === false;
                  return (
                    <button
                      key={g.id}
                      type="button"
                      data-cm-idx={idx}
                      className={`cm-grid-card ${active ? "focus" : ""} ${uninst ? "uninst" : ""}`}
                      onClick={() => {
                        setFocusZone("grid");
                        if (focusIdx === idx) void launchOrInstall(g, false);
                        else setFocusIdx(idx);
                      }}
                    >
                      <div className="cm-grid-art">
                        <ConsoleArt
                          coverUrl={g.cover_url}
                          heroUrl={g.hero_url}
                          alt={g.name}
                          frame="portrait"
                          fallbackSize={28}
                        />
                        <span className="cm-tile-store" title={g.launcher}>
                          <StoreGlyph launcher={g.launcher} size={12} />
                        </span>
                        {isFav && (
                          <span className="cm-tile-fav" aria-label="Favorito">
                            {ConsoleNavIcons.star(true)}
                          </span>
                        )}
                        {uninst && <span className="cm-tile-uninst">Na conta</span>}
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
            {guideOpen
              ? "Selecionar"
              : cardGame
                ? cardActions[cardBtnIdx]?.label ?? "Confirmar"
                : focusZone === "filters"
                  ? "Aplicar filtro"
                  : focusedGame?.installed === false
                    ? "Instalar"
                    : "Jogar"}
          </span>
          {!guideOpen && !cardGame && (
            <>
              <span>
                <PadGlyph kind={padKind} role="card" size={18} />
                GameCard
              </span>
              <span>
                <PadGlyph kind={padKind} role="fav" size={18} />
                Favoritar
              </span>
            </>
          )}
          <span>
            <PadGlyph kind={padKind} role="back" size={18} />
            {cardGame || guideOpen
              ? "Fechar"
              : focusZone === "filters"
                ? "Voltar à grade"
                : activeTab === "home"
                  ? "Modo Desktop"
                  : "Voltar"}
          </span>
          <span>
            <PadGlyph kind={padKind} role="guide" size={18} />
            Guide
          </span>
        </div>
        <span className="cm-footer-tag">
          VONRYX Console · {list.length} {list.length === 1 ? "jogo" : "jogos"}
        </span>
      </footer>

      {/* Guide Flutuante Lateral */}
      {guideOpen && (
        <div className="cm-overlay" onClick={() => setGuideOpen(false)}>
          <aside className="cm-guide" onClick={(e) => e.stopPropagation()}>
            <div className="cm-guide-tabs">
              {GUIDE_TABS.map((gt) => (
                <button
                  key={gt.id}
                  type="button"
                  className={guideTab === gt.id ? "on" : ""}
                  onClick={() => {
                    setGuideTab(gt.id);
                    setGuideFocusIdx(0);
                  }}
                >
                  {gt.label}
                </button>
              ))}
            </div>

            <div className="cm-guide-body">
              {guideTab === "quick" && (
                <div className="cm-guide-list">
                  {recentOrder.slice(0, 5).map((g, idx) => (
                    <button
                      key={g.id}
                      type="button"
                      className={`cm-guide-item ${guideFocusIdx === idx ? "focus" : ""}`}
                      onMouseEnter={() => setGuideFocusIdx(idx)}
                      onClick={() => activateGuideItem(idx)}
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
                  {PAD_PREFS.map((p, idx) => (
                    <button
                      key={p.id}
                      type="button"
                      className={`cm-guide-item ${padPref === p.id ? "on" : ""} ${guideFocusIdx === idx ? "focus" : ""}`}
                      onMouseEnter={() => setGuideFocusIdx(idx)}
                      onClick={() => activateGuideItem(idx)}
                    >
                      <span>{p.label}</span>
                    </button>
                  ))}
                </div>
              )}

              {guideTab === "system" && (
                <div className="cm-guide-list">
                  <button
                    type="button"
                    className={`cm-guide-item ${guideFocusIdx === 0 ? "focus" : ""}`}
                    disabled={syncing}
                    onMouseEnter={() => setGuideFocusIdx(0)}
                    onClick={() => activateGuideItem(0)}
                  >
                    <span>{syncing ? "Sincronizando bibliotecas…" : "Sincronizar Lojas e Emuladores"}</span>
                  </button>
                  <button
                    type="button"
                    className={`cm-guide-item primary ${guideFocusIdx === 1 ? "focus" : ""}`}
                    onMouseEnter={() => setGuideFocusIdx(1)}
                    onClick={() => activateGuideItem(1)}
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

      {/* GameCard Modal */}
      {cardGame && (
        <div className="cm-overlay center" onClick={() => setCardGameId(null)}>
          <div className="cm-card-modal" onClick={(e) => e.stopPropagation()}>
            <div className="cm-card-banner">
              {cardGame.hero_url && !cardHeroBroken ? (
                <img
                  className="cm-card-banner-img"
                  src={cardGame.hero_url}
                  alt=""
                  onError={() => setCardHeroBroken(true)}
                />
              ) : cardGame.cover_url ? (
                <img className="cm-card-banner-img soft" src={cardGame.cover_url} alt="" />
              ) : null}
              <div className="cm-card-banner-scrim" />
              <div className="cm-card-banner-row">
                {(!cardGame.hero_url || cardHeroBroken) && cardGame.cover_url && (
                  <div className="cm-card-mini-cover">
                    <ConsoleArt
                      coverUrl={cardGame.cover_url}
                      heroUrl={null}
                      alt={cardGame.name}
                      frame="portrait"
                      fallbackSize={20}
                    />
                  </div>
                )}
                <div className="cm-card-banner-txt">
                  <span className="cm-store-badge">
                    <StoreGlyph launcher={cardGame.launcher} size={13} />
                    <span>{cardGame.launcher}</span>
                  </span>
                  <h2>{cardGame.name}</h2>
                </div>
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
                {cardActions.map((act, idx) => {
                  const focused = idx === cardBtnIdx;
                  if (act.id === "play") {
                    return (
                      <button
                        key={act.id}
                        type="button"
                        className={`cm-btn-pri${focused ? " focus" : ""}`}
                        disabled={busyAction === cardGame.id}
                        onMouseEnter={() => setCardBtnIdx(idx)}
                        onClick={() => activateCardAction(idx)}
                      >
                        <PadGlyph kind={padKind} role="accept" size={18} />
                        <span>{busyAction === cardGame.id ? "Abrindo…" : act.label}</span>
                      </button>
                    );
                  }
                  return (
                    <button
                      key={act.id}
                      type="button"
                      className={`cm-btn-sec${act.id === "close" ? " cm-ml-auto" : ""}${focused ? " focus" : ""}`}
                      disabled={act.id === "measure" && busyAction === cardGame.id}
                      onMouseEnter={() => setCardBtnIdx(idx)}
                      onClick={() => activateCardAction(idx)}
                    >
                      {act.id === "fav" && ConsoleNavIcons.star(favIds.has(cardGame.id))}
                      <span>{act.label}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
