import { CSSProperties, memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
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
type LibBucket = "installed" | "all" | "uninstalled" | `store:${string}`;
type LibSort = "recent" | "alpha" | "playtime";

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

const SORT_LABELS: Record<LibSort, string> = {
  recent: "Recentes",
  alpha: "Nome (A–Z)",
  playtime: "Mais jogados",
};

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

// Cache leve da proporção natural das capas/banners para enquadramento limpo sem layout shift
const artRatioCache = new Map<string, number>();

/**
 * Renderização limpa para tiles quadrados 1:1 e mini-capas:
 * - Prioriza `squareUrl` (tile 1:1 nativo de Xbox/PSN/Nintendo/SteamGridDB).
 * - Quando só existe capa 2:3 ou hero 16:9, aplica enquadramento edge-to-edge sem barras borradas.
 */
const ConsoleArt = memo(function ConsoleArt({
  squareUrl,
  coverUrl,
  heroUrl,
  alt,
  frame = "square",
  fallbackSize = 28,
}: {
  squareUrl?: string | null;
  coverUrl?: string | null;
  heroUrl?: string | null;
  alt: string;
  frame?: "square" | "portrait";
  fallbackSize?: number;
}) {
  const candidates = useMemo(() => {
    const out: string[] = [];
    const push = (u?: string | null) => {
      if (u && !out.includes(u)) out.push(u);
    };
    if (frame === "square") {
      push(squareUrl);
      push(coverUrl);
      push(heroUrl);
    } else {
      push(coverUrl);
      push(squareUrl);
      push(heroUrl);
    }
    return out;
  }, [squareUrl, coverUrl, heroUrl, frame]);

  const [candIdx, setCandIdx] = useState(0);
  const src = candidates[candIdx] ?? null;
  const isNativeSquare = Boolean(src && squareUrl && src === squareUrl);

  const [fitMode, setFitMode] = useState<"cover-center" | "cover-top" | "contain-wide">(() => {
    if (isNativeSquare) return "cover-center";
    const ratio = src ? artRatioCache.get(src) : undefined;
    if (!ratio) return "cover-center";
    if (ratio < 0.85) return "cover-top";
    if (frame === "square" && ratio > 1.32) return "contain-wide";
    return "cover-center";
  });

  useEffect(() => {
    setCandIdx(0);
  }, [squareUrl, coverUrl, heroUrl]);

  useEffect(() => {
    if (!src || isNativeSquare) {
      setFitMode("cover-center");
      return;
    }
    const ratio = artRatioCache.get(src);
    if (!ratio) {
      setFitMode("cover-center");
    } else if (ratio < 0.85) {
      setFitMode("cover-top");
    } else if (frame === "square" && ratio > 1.32) {
      setFitMode("contain-wide");
    } else {
      setFitMode("cover-center");
    }
  }, [src, isNativeSquare, frame]);

  if (!src) {
    return (
      <div className="cm-tile-fallback">
        <MonolithMark size={fallbackSize} mode="static" />
      </div>
    );
  }

  return (
    <>
      {fitMode === "contain-wide" && (
        <img className="cm-tile-bg" src={src} alt="" aria-hidden="true" loading="lazy" decoding="async" />
      )}
      <img
        className={`cm-tile-img ${fitMode}`}
        src={src}
        alt={alt}
        loading="lazy"
        decoding="async"
        onLoad={(e) => {
          const img = e.currentTarget;
          if (img.naturalWidth > 0 && img.naturalHeight > 0) {
            const ratio = img.naturalWidth / img.naturalHeight;
            artRatioCache.set(src, ratio);
            if (!isNativeSquare) {
              if (ratio < 0.85) setFitMode("cover-top");
              else if (frame === "square" && ratio > 1.32) setFitMode("contain-wide");
              else setFitMode("cover-center");
            }
          }
        }}
        onError={() => {
          setCandIdx((i) => i + 1);
        }}
      />
    </>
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
  const [tabDir, setTabDir] = useState<"left" | "right" | "fade">("fade");
  const [focusIdx, setFocusIdx] = useState(0);
  const [homeZone, setHomeZone] = useState<"strip" | "hub">("strip");
  const [hubIdx, setHubIdx] = useState(0);
  const [focusZone, setFocusZone] = useState<"grid" | "rail">("grid");
  const [libBucket, setLibBucket] = useState<LibBucket>("installed");
  const [libSort, setLibSort] = useState<LibSort>("recent");
  const [searchQuery, setSearchQuery] = useState("");
  const [padPref, setPadPref] = useState<PadPreference>(() => readPadPreference());
  const [guideOpen, setGuideOpen] = useState(false);
  const [guideTab, setGuideTab] = useState<GuideTab>("quick");
  const [guideFocusIdx, setGuideFocusIdx] = useState(0);
  const [cardGameId, setCardGameId] = useState<string | null>(null);
  const [cardBtnIdx, setCardBtnIdx] = useState(0);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [syncing, setSyncing] = useState(false);
  const [refreshingArt, setRefreshingArt] = useState(false);
  const [renderLimit, setRenderLimit] = useState(80);
  const [wallBroken, setWallBroken] = useState(false);
  const [cardHeroBroken, setCardHeroBroken] = useState(false);
  const [clock, setClock] = useState(() =>
    new Date().toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })
  );

  const gridScrollRef = useRef<HTMLDivElement | null>(null);
  const gridRef = useRef<HTMLDivElement | null>(null);
  const stripRef = useRef<HTMLDivElement | null>(null);
  const libRailRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const lastGuideAtRef = useRef(0);

  useEffect(() => {
    const id = window.setInterval(() => {
      setClock(new Date().toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" }));
    }, 15_000);
    return () => window.clearInterval(id);
  }, []);

  const visibleBase = useMemo(() => {
    return games.filter((g) => !hiddenIds.has(g.id));
  }, [games, hiddenIds]);

  const lastSessionMap = useMemo(() => {
    const map = new Map<string, number>();
    for (const s of sessions) {
      const ts = Date.parse(s.started_at || s.ended_at || "") || 0;
      const prev = map.get(s.game_id) ?? 0;
      if (ts > prev) map.set(s.game_id, ts);
    }
    return map;
  }, [sessions]);

  // Ordena recentes por última sessão salva, depois favoritos, depois tempo de jogo
  const recentOrder = useMemo(() => {
    return [...visibleBase]
      .filter((g) => g.installed !== false)
      .sort((a, b) => {
        const sa = lastSessionMap.get(a.id) ?? 0;
        const sb = lastSessionMap.get(b.id) ?? 0;
        if (sb !== sa) return sb - sa;
        const fa = favIds.has(a.id) ? 1 : 0;
        const fb = favIds.has(b.id) ? 1 : 0;
        if (fb !== fa) return fb - fa;
        return (b.playtime_mins ?? 0) - (a.playtime_mins ?? 0) || a.name.localeCompare(b.name, "pt-BR");
      });
  }, [visibleBase, lastSessionMap, favIds]);

  const libraryBuckets = useMemo(() => {
    const installedCount = visibleBase.filter((g) => g.installed !== false).length;
    const uninstalledCount = visibleBase.length - installedCount;
    const storeCounts = new Map<string, number>();
    for (const g of visibleBase) {
      const l = g.launcher || "Outros";
      storeCounts.set(l, (storeCounts.get(l) ?? 0) + 1);
    }
    const stores = [...storeCounts.entries()]
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0], "pt-BR"))
      .map(([name, count]) => ({
        id: `store:${name}` as LibBucket,
        label: name,
        launcher: name,
        count,
      }));

    const out: { id: LibBucket; label: string; launcher?: string; count: number; section?: "status" | "store" }[] = [
      { id: "installed", label: "Instalados", count: installedCount, section: "status" },
      { id: "all", label: "Todos no catálogo", count: visibleBase.length, section: "status" },
    ];
    if (uninstalledCount > 0) {
      out.push({ id: "uninstalled", label: "Na conta", count: uninstalledCount, section: "status" });
    }
    for (const st of stores) {
      out.push({ ...st, section: "store" });
    }
    return out;
  }, [visibleBase]);

  const activeTab = TABS[tabIdx]?.id ?? "home";

  const sortGames = useCallback(
    (items: Game[]) => {
      return [...items].sort((a, b) => {
        const ia = a.installed !== false ? 1 : 0;
        const ib = b.installed !== false ? 1 : 0;
        if (ib !== ia) return ib - ia;
        if (libSort === "recent") {
          const sa = lastSessionMap.get(a.id) ?? 0;
          const sb = lastSessionMap.get(b.id) ?? 0;
          if (sb !== sa) return sb - sa;
          const pa = a.playtime_mins ?? 0;
          const pb = b.playtime_mins ?? 0;
          if (pb !== pa) return pb - pa;
        } else if (libSort === "playtime") {
          const pa = a.playtime_mins ?? 0;
          const pb = b.playtime_mins ?? 0;
          if (pb !== pa) return pb - pa;
        }
        return a.name.localeCompare(b.name, "pt-BR");
      });
    },
    [libSort, lastSessionMap]
  );

  const list = useMemo(() => {
    if (activeTab === "home") {
      // Dashboard enxuto: prioriza os mais recentes/instalados (máx. 7) para não poluir a tela inicial
      const base = recentOrder.length > 0 ? recentOrder : visibleBase;
      return base.slice(0, 7);
    }
    let items = visibleBase;
    if (activeTab === "favs") {
      items = items.filter((g) => favIds.has(g.id));
    } else if (activeTab === "emus") {
      items = items.filter(isEmulatorGame);
    } else if (activeTab === "library") {
      if (libBucket === "installed") items = items.filter((g) => g.installed !== false);
      else if (libBucket === "uninstalled") items = items.filter((g) => g.installed === false);
      else if (libBucket.startsWith("store:")) {
        const target = libBucket.slice(6);
        items = items.filter((g) => (g.launcher || "Outros") === target);
      }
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
    return sortGames(items);
  }, [activeTab, recentOrder, visibleBase, favIds, libBucket, searchQuery, sortGames]);

  // Ao trocar de aba, define a zona inicial (Biblioteca inicia na lista de plataformas) e foca a busca
  useEffect(() => {
    setHomeZone("strip");
    setFocusZone(activeTab === "library" ? "rail" : "grid");
    setRenderLimit(80);
    if (gridScrollRef.current) gridScrollRef.current.scrollTop = 0;
    if (activeTab === "search") {
      requestAnimationFrame(() => searchInputRef.current?.focus());
    }
  }, [activeTab]);

  // Ao trocar de plataforma no rail, apenas reinicia a lista sem roubar o foco para o jogo
  useEffect(() => {
    setRenderLimit(80);
    if (gridScrollRef.current) gridScrollRef.current.scrollTop = 0;
  }, [libBucket]);

  useEffect(() => {
    setFocusIdx((prev) => (list.length === 0 ? 0 : Math.min(prev, list.length - 1)));
  }, [list.length]);

  useEffect(() => {
    if (activeTab !== "home" && focusIdx >= renderLimit - 20 && renderLimit < list.length) {
      setRenderLimit((n) => Math.min(list.length, n + 80));
    }
  }, [focusIdx, renderLimit, list.length, activeTab]);

  const focusedGame = list[focusIdx] ?? null;
  const cardGame = useMemo(
    () => (cardGameId ? visibleBase.find((g) => g.id === cardGameId) ?? null : null),
    [cardGameId, visibleBase]
  );

  useEffect(() => {
    setWallBroken(false);
  }, [focusedGame?.id]);

  // Mantém o tile ou item lateral focado visível
  useEffect(() => {
    const behavior: ScrollBehavior = animations ? "smooth" : "auto";
    if (focusZone === "rail" && activeTab === "library") {
      const el = libRailRef.current?.querySelector<HTMLElement>(".cm-lib-cat.on");
      el?.scrollIntoView({ block: "nearest", inline: "nearest", behavior });
      return;
    }
    const container = activeTab === "home" ? stripRef.current : gridRef.current;
    if (!container) return;
    const el = container.querySelector<HTMLElement>(`[data-cm-idx="${focusIdx}"]`);
    if (el) {
      el.scrollIntoView({ block: "nearest", inline: "nearest", behavior });
    }
  }, [focusIdx, focusZone, activeTab, libBucket, animations]);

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

  const runArtRefresh = useCallback(async () => {
    if (refreshingArt) return;
    setRefreshingArt(true);
    try {
      const res = await api.refreshMetadata(false);
      setGames(res.games);
      notify(
        res.updated > 0
          ? `${res.updated} capas e tiles 1:1 atualizados`
          : "Capas e tiles 1:1 já estão em dia"
      );
    } catch (e) {
      notify(String(e), true);
    } finally {
      setRefreshingArt(false);
    }
  }, [refreshingArt, setGames, notify]);

  const cycleSort = useCallback(() => {
    setLibSort((prev) => (prev === "recent" ? "alpha" : prev === "alpha" ? "playtime" : "recent"));
    setFocusIdx(0);
  }, []);

  const installedCount = useMemo(
    () => visibleBase.filter((g) => g.installed !== false).length,
    [visibleBase]
  );
  const favCount = useMemo(
    () => visibleBase.filter((g) => favIds.has(g.id)).length,
    [visibleBase, favIds]
  );
  const emuCount = useMemo(() => visibleBase.filter(isEmulatorGame).length, [visibleBase]);

  const homeHubItems = useMemo(
    () => [
      {
        id: "library" as ConsoleTab,
        label: "Biblioteca",
        sub: `${visibleBase.length} no catálogo · ${installedCount} instalados`,
        icon: "grid" as const,
      },
      {
        id: "favs" as ConsoleTab,
        label: "Favoritos",
        sub: favCount > 0 ? `${favCount} ${favCount === 1 ? "jogo salvo" : "jogos salvos"}` : "Nenhum marcado ainda",
        icon: "star" as const,
      },
      {
        id: "emus" as ConsoleTab,
        label: "Emuladores",
        sub: emuCount > 0 ? `${emuCount} ${emuCount === 1 ? "clássico" : "clássicos"}` : "RPCS3, PCSX2, Switch…",
        icon: "pad" as const,
      },
      {
        id: "search" as ConsoleTab,
        label: "Buscar",
        sub: "Nome, loja, estúdio ou gênero",
        icon: "search" as const,
      },
    ],
    [visibleBase.length, installedCount, favCount, emuCount]
  );

  const openHubTab = useCallback((target: ConsoleTab) => {
    const idx = TABS.findIndex((t) => t.id === target);
    if (idx >= 0) {
      setTabDir("right");
      setTabIdx(idx);
      setFocusIdx(0);
      setHomeZone("strip");
    }
  }, []);

  const getGridCols = useCallback(() => {
    const el = gridRef.current;
    if (!el) return 4;
    const tpl = window.getComputedStyle(el).gridTemplateColumns;
    if (tpl && tpl !== "none") {
      const count = tpl.trim().split(/\s+/).filter(Boolean).length;
      if (count >= 1) return count;
    }
    const w = el.clientWidth;
    return Math.max(2, Math.floor((w + 20) / (220 + 20)));
  }, []);

  /**
   * Pagina a grade da Biblioteca / Favoritos / Emuladores / Buscar usando LT / RT:
   * mede quantas linhas cabem na área visível e rola `visibleRows - 1` linhas por vez
   * (ex.: 3 linhas visíveis -> avança ou volta 2 linhas).
   */
  const scrollGridByPage = useCallback(
    (dir: 1 | -1) => {
      if (list.length === 0) return;
      const cols = getGridCols();
      const scrollEl = gridScrollRef.current;
      const gridEl = gridRef.current;
      let jumpRows = 2;
      if (scrollEl && gridEl) {
        const cards = gridEl.querySelectorAll<HTMLElement>(".cm-sq-card");
        const first = cards[0];
        if (first) {
          const firstRect = first.getBoundingClientRect();
          let rowStep = firstRect.height + 20;
          if (cards.length > cols && cards[cols]) {
            const diff = cards[cols].getBoundingClientRect().top - firstRect.top;
            if (diff > 20) rowStep = diff;
          }
          const visibleRows = Math.max(2, Math.floor((scrollEl.clientHeight + 12) / Math.max(1, rowStep)));
          jumpRows = Math.max(1, visibleRows - 1);
        }
      }
      if (activeTab === "library" && focusZone === "rail" && dir > 0) {
        setFocusZone("grid");
      }
      const nextIdx =
        dir > 0
          ? Math.min(list.length - 1, focusIdx + jumpRows * cols)
          : Math.max(0, focusIdx - jumpRows * cols);
      if (dir > 0) {
        setRenderLimit((n) => Math.max(n, Math.min(list.length, nextIdx + cols * 8)));
      }
      setFocusIdx(nextIdx);
    },
    [list.length, getGridCols, activeTab, focusZone, focusIdx]
  );

  const cardActions = useMemo(() => {
    if (!cardGame) return [] as { id: string; label: string }[];
    const inst = cardGame.installed !== false;
    const out: { id: string; label: string }[] = [
      { id: "play", label: inst ? "Jogar Agora" : "Instalar" },
      { id: "fav", label: favIds.has(cardGame.id) ? "Favorito" : "Favoritar" },
    ];
    if (inst) out.push({ id: "folder", label: "Pasta" });
    out.push({ id: "close", label: "Fechar" });
    return out;
  }, [cardGame, favIds]);

  useEffect(() => {
    setCardBtnIdx(0);
    setCardHeroBroken(false);
  }, [cardGameId]);

  const guideItemCount = useMemo(() => {
    if (guideTab === "quick") return Math.min(5, recentOrder.length);
    if (guideTab === "pad") return PAD_PREFS.length;
    return 3; // Sincronizar + Atualizar tiles + Voltar ao Desktop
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
          void launchOrInstall(g);
        }
      } else if (guideTab === "pad") {
        const pref = PAD_PREFS[idx];
        if (pref) updatePadPref(pref.id);
      } else {
        if (idx === 0) void runSync();
        else if (idx === 1) void runArtRefresh();
        else {
          setGuideOpen(false);
          onExitConsole();
        }
      }
    },
    [guideTab, recentOrder, launchOrInstall, updatePadPref, runSync, runArtRefresh, onExitConsole]
  );

  const activateCardAction = useCallback(
    (idx: number) => {
      if (!cardGame) return;
      const act = cardActions[idx];
      if (!act) return;
      if (act.id === "play") void launchOrInstall(cardGame);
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
        const now = Date.now();
        if (now - lastGuideAtRef.current < 240) return;
        lastGuideAtRef.current = now;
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
        if (activeTab === "home" && homeZone === "hub") {
          setHomeZone("strip");
          return;
        }
        if (activeTab === "library" && focusZone === "grid") {
          setFocusZone("rail");
          return;
        }
        if (tabIdx !== 0) {
          setTabDir("left");
          setTabIdx(0);
          setFocusIdx(0);
          return;
        }
        onExitConsole();
        return;
      }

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
        setTabDir("left");
        setTabIdx((i) => (i - 1 + TABS.length) % TABS.length);
        setFocusIdx(0);
        return;
      }
      if (action === "RB") {
        setTabDir("right");
        setTabIdx((i) => (i + 1) % TABS.length);
        setFocusIdx(0);
        return;
      }
      if (action === "RT" && activeTab !== "home") {
        scrollGridByPage(1);
        return;
      }
      if (action === "LT" && activeTab !== "home") {
        scrollGridByPage(-1);
        return;
      }

      // Navegação nos atalhos rápidos do Início ("Acesso rápido")
      if (activeTab === "home" && homeZone === "hub") {
        if (action === "RIGHT") {
          setHubIdx((i) => (i + 1) % homeHubItems.length);
        } else if (action === "LEFT") {
          setHubIdx((i) => (i - 1 + homeHubItems.length) % homeHubItems.length);
        } else if (action === "UP") {
          setHomeZone("strip");
        } else if (action === "ACCEPT") {
          const item = homeHubItems[hubIdx];
          if (item) openHubTab(item.id);
        }
        return;
      }

      // Navegação na coluna lateral esquerda da Biblioteca ("Meus Jogos e Apps")
      if (activeTab === "library" && focusZone === "rail") {
        const curIdx = Math.max(
          0,
          libraryBuckets.findIndex((b) => b.id === libBucket)
        );
        if (action === "DOWN") {
          const next = libraryBuckets[(curIdx + 1) % libraryBuckets.length];
          if (next) {
            setLibBucket(next.id);
            setFocusIdx(0);
          }
        } else if (action === "UP") {
          const next = libraryBuckets[(curIdx - 1 + libraryBuckets.length) % libraryBuckets.length];
          if (next) {
            setLibBucket(next.id);
            setFocusIdx(0);
          }
        } else if (action === "RIGHT" || action === "ACCEPT") {
          if (list.length > 0) {
            setFocusIdx(0);
            setFocusZone("grid");
          }
        }
        return;
      }

      if (list.length === 0) {
        if (activeTab === "home" && action === "DOWN") setHomeZone("hub");
        else if (activeTab === "library" && action === "LEFT") setFocusZone("rail");
        else if (activeTab === "search" && action === "UP") searchInputRef.current?.focus();
        return;
      }

      if (action === "RIGHT") {
        setFocusIdx((i) => (i + 1) % list.length);
      } else if (action === "LEFT") {
        if (activeTab === "library") {
          const cols = getGridCols();
          if (focusIdx % cols === 0) {
            setFocusZone("rail");
            return;
          }
        }
        setFocusIdx((i) => (i - 1 + list.length) % list.length);
      } else if (action === "DOWN") {
        if (activeTab === "home") {
          setHomeZone("hub");
        } else {
          const cols = getGridCols();
          setFocusIdx((i) => Math.min(list.length - 1, i + cols));
        }
      } else if (action === "UP") {
        if (activeTab === "home") return;
        const cols = getGridCols();
        if (focusIdx < cols && activeTab === "search") {
          searchInputRef.current?.focus();
          return;
        }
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
      cardActions.length,
      cardBtnIdx,
      guideOpen,
      guideTab,
      guideItemCount,
      guideFocusIdx,
      tabIdx,
      activeTab,
      homeZone,
      hubIdx,
      homeHubItems,
      openHubTab,
      focusZone,
      focusIdx,
      libraryBuckets,
      libBucket,
      list.length,
      focusedGame,
      getGridCols,
      scrollGridByPage,
      activateGuideItem,
      activateCardAction,
      launchOrInstall,
      onToggleFav,
      onExitConsole,
    ]
  );

  const handlePadActionRef = useRef(handlePadAction);
  handlePadActionRef.current = handlePadAction;

  // Pausa automática da Xbox Game Bar no botão XB enquanto o Modo Console está ativo + listener XInput nativo
  useEffect(() => {
    void api.setConsoleModeActive(true).catch(() => {});
    let unlisten: (() => void) | undefined;
    void listen("console-guide-pressed", () => {
      handlePadActionRef.current("GUIDE");
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
      void api.setConsoleModeActive(false).catch(() => {});
    };
  }, []);

  const padState = useGamepadNav(true, padPref, handlePadAction);
  const padKind = padState.effectiveKind;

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
      } else if (e.key === "PageDown") {
        e.preventDefault();
        handlePadAction("RT");
      } else if (e.key === "PageUp") {
        e.preventDefault();
        handlePadAction("LT");
      } else if ((e.key === "s" || e.key === "S") && activeTab !== "home") {
        cycleSort();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [handlePadAction, searchQuery, activeTab, cycleSort]);

  const hasHeroWallpaper = Boolean(focusedGame?.hero_url);
  const wallpaperUrl = !wallBroken
    ? focusedGame?.hero_url || focusedGame?.square_url || focusedGame?.cover_url || null
    : null;
  const focusedHours = formatHours(focusedGame?.playtime_mins);
  const displayedGrid = activeTab === "home" ? list : list.slice(0, renderLimit);
  const activeBucketMeta = libraryBuckets.find((b) => b.id === libBucket);
  const statusBuckets = libraryBuckets.filter((b) => b.section === "status");
  const storeBuckets = libraryBuckets.filter((b) => b.section === "store");

  return (
    <div className="cm-root" role="region" aria-label="Modo Console VONRYX">
      {/* Arte hero dinâmica no fundo */}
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
      <div className={activeTab === "home" ? "cm-scrim" : "cm-scrim sub"} />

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
                setTabDir(idx < tabIdx ? "left" : idx > tabIdx ? "right" : "fade");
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
        <div
          key={activeTab}
          className={`cm-stage-inner${animations ? ` anim-${tabDir}` : ""}`}
        >
        {activeTab === "home" ? (
          <div className="cm-home">
            {focusedGame ? (
              <div key={focusedGame.id} className={`cm-hero-info${animations ? " anim" : ""}`}>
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
              <div className="cm-home-section">
                <div className="cm-home-head">
                  <span className="cm-home-eyebrow">
                    {recentOrder.length > 0 ? "Continuar jogando" : "Destaques da conta"}
                  </span>
                  <span className="cm-home-summary">
                    {installedCount} instalados · {visibleBase.length} no catálogo
                  </span>
                </div>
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
                    const active = homeZone === "strip" && idx === focusIdx;
                    const lead = idx === 0;
                    const isFav = favIds.has(g.id);
                    return (
                      <button
                        key={g.id}
                        type="button"
                        data-cm-idx={idx}
                        className={`cm-tile ${lead ? "lead" : ""} ${active ? "focus" : ""}`}
                        style={{ "--ci": Math.min(idx, 12) } as CSSProperties}
                        onClick={() => {
                          setHomeZone("strip");
                          if (focusIdx === idx) void launchOrInstall(g);
                          else setFocusIdx(idx);
                        }}
                      >
                        <ConsoleArt
                          squareUrl={g.square_url}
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
              </div>
            )}

            <div className="cm-home-hub" aria-label="Acesso rápido">
              {homeHubItems.map((item, idx) => {
                const active = homeZone === "hub" && hubIdx === idx;
                return (
                  <button
                    key={item.id}
                    type="button"
                    className={`cm-hub-card${active ? " focus" : ""}`}
                    onMouseEnter={() => {
                      setHomeZone("hub");
                      setHubIdx(idx);
                    }}
                    onClick={() => openHubTab(item.id)}
                  >
                    <span className="cm-hub-ic">
                      {item.icon === "grid"
                        ? ConsoleNavIcons.grid
                        : item.icon === "star"
                          ? ConsoleNavIcons.star(true)
                          : item.icon === "pad"
                            ? ConsoleNavIcons.gamepad
                            : ConsoleNavIcons.search}
                    </span>
                    <div className="cm-hub-meta">
                      <b>{item.label}</b>
                      <span>{item.sub}</span>
                    </div>
                  </button>
                );
              })}
            </div>
          </div>
        ) : (
          <div className={`cm-lib-shell${activeTab === "library" ? " with-rail" : ""}`}>
            {activeTab === "library" && (
              <aside
                ref={libRailRef}
                className={`cm-lib-rail${focusZone === "rail" ? " zone-active" : ""}`}
                aria-label="Categorias da biblioteca"
              >
                <div className="cm-lib-rail-head">
                  <span>Meus Jogos</span>
                  <PadGlyph kind={padKind} role="lt" size={16} />
                </div>

                <div className="cm-lib-rail-group">
                  {statusBuckets.map((b) => {
                    const active = libBucket === b.id;
                    return (
                      <button
                        key={b.id}
                        type="button"
                        className={`cm-lib-cat${active ? " on" : ""}${focusZone === "rail" && active ? " focus" : ""}`}
                        onClick={() => {
                          setLibBucket(b.id);
                          setFocusIdx(0);
                          setFocusZone("rail");
                        }}
                      >
                        <span className="cm-lib-cat-lbl">{b.label}</span>
                        <em>{b.count}</em>
                      </button>
                    );
                  })}
                </div>

                {storeBuckets.length > 0 && (
                  <>
                    <div className="cm-lib-rail-sep" />
                    <div className="cm-lib-rail-sub">Lojas e emuladores</div>
                    <div className="cm-lib-rail-group scroll">
                      {storeBuckets.map((b) => {
                        const active = libBucket === b.id;
                        return (
                          <button
                            key={b.id}
                            type="button"
                            className={`cm-lib-cat${active ? " on" : ""}${focusZone === "rail" && active ? " focus" : ""}`}
                            onClick={() => {
                              setLibBucket(b.id);
                              setFocusIdx(0);
                              setFocusZone("rail");
                            }}
                          >
                            <span className="cm-lib-cat-ic">
                              <StoreGlyph launcher={b.launcher ?? b.label} size={13} />
                            </span>
                            <span className="cm-lib-cat-lbl">{b.label}</span>
                            <em>{b.count}</em>
                          </button>
                        );
                      })}
                    </div>
                  </>
                )}
              </aside>
            )}

            <div className="cm-lib-main">
              <div className="cm-lib-head">
                <div className="cm-lib-title">
                  <h2>
                    {activeTab === "library"
                      ? activeBucketMeta?.label ?? "Biblioteca"
                      : activeTab === "favs"
                        ? "Favoritos"
                        : activeTab === "emus"
                          ? "Emuladores e Clássicos"
                          : "Buscar na Biblioteca"}
                  </h2>
                  <span className="cm-lib-count">
                    {list.length} {list.length === 1 ? "jogo" : "jogos"}
                  </span>
                </div>

                <div className="cm-lib-tools">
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
                        placeholder="Nome, loja, estúdio ou gênero…"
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

                  <button
                    type="button"
                    className="cm-tool-pill"
                    onClick={cycleSort}
                    title="Alternar ordenação (S)"
                  >
                    <span>Ordem: {SORT_LABELS[libSort]}</span>
                  </button>

                  <button
                    type="button"
                    className="cm-tool-pill"
                    disabled={refreshingArt}
                    onClick={() => void runArtRefresh()}
                    title="Buscar tiles quadrados 1:1 e capas faltantes"
                  >
                    <span>{refreshingArt ? "Buscando artes…" : "Atualizar tiles 1:1"}</span>
                  </button>
                </div>
              </div>

              {list.length > 0 ? (
                <div
                  className="cm-grid-scroll"
                  ref={gridScrollRef}
                  onScroll={(e) => {
                    const el = e.currentTarget;
                    if (
                      renderLimit < list.length &&
                      el.scrollTop + el.clientHeight >= el.scrollHeight - 420
                    ) {
                      setRenderLimit((n) => Math.min(list.length, n + 80));
                    }
                  }}
                >
                  <div
                    key={`${activeTab}:${libBucket}:${libSort}`}
                    className={`cm-grid${animations ? " anim-wave" : ""}`}
                    ref={gridRef}
                  >
                    {displayedGrid.map((g, idx) => {
                      const active = (activeTab !== "library" || focusZone === "grid") && idx === focusIdx;
                      const isFav = favIds.has(g.id);
                      const uninst = g.installed === false;
                      return (
                        <div
                          key={g.id}
                          role="button"
                          tabIndex={0}
                          data-cm-idx={idx}
                          style={{ "--ci": Math.min(idx, 18) } as CSSProperties}
                          className={`cm-sq-card ${active ? "focus" : ""} ${uninst ? "uninst" : ""}`}
                          onClick={() => {
                            setFocusZone("grid");
                            if (focusIdx === idx) void launchOrInstall(g);
                            else setFocusIdx(idx);
                          }}
                          onKeyDown={(e) => {
                            if (e.key === "Enter" || e.key === " ") {
                              e.preventDefault();
                              setFocusZone("grid");
                              if (focusIdx === idx) void launchOrInstall(g);
                              else setFocusIdx(idx);
                            }
                          }}
                        >
                          <div className="cm-sq-inner">
                            <ConsoleArt
                              squareUrl={g.square_url}
                              coverUrl={g.cover_url}
                              heroUrl={g.hero_url}
                              alt={g.name}
                              frame="square"
                              fallbackSize={30}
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
                            {uninst && <span className="cm-sq-uninst">Na conta</span>}
                            <span className="cm-tile-name">{g.name}</span>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </div>
              ) : (
                <div className="cm-empty">
                  <h2>Nenhum jogo nesta seção</h2>
                  <p>Selecione outra categoria à esquerda ou limpe a busca.</p>
                </div>
              )}

              {activeTab === "library" && focusZone === "rail" ? (
                <div className="cm-focus-bar">
                  <div className="cm-focus-meta">
                    <b>{activeBucketMeta?.label ?? "Biblioteca"}</b>
                    <span>
                      {list.length} {list.length === 1 ? "jogo" : "jogos"} · Role as plataformas com ↑ ↓ e escolha um jogo quando quiser
                    </span>
                  </div>
                  {list.length > 0 && (
                    <div className="cm-focus-actions">
                      <button
                        type="button"
                        className="cm-btn-pri sm"
                        onClick={() => {
                          setFocusIdx(0);
                          setFocusZone("grid");
                        }}
                      >
                        <PadGlyph kind={padKind} role="accept" size={17} />
                        <span>Escolher jogo</span>
                      </button>
                    </div>
                  )}
                </div>
              ) : focusedGame && (
                <div key={focusedGame.id} className={`cm-focus-bar${animations ? " anim" : ""}`}>
                  <div className="cm-focus-meta">
                    <b>{focusedGame.name}</b>
                    <span>
                      {focusedGame.launcher}
                      {focusedGame.developer ? ` · ${focusedGame.developer}` : ""}
                      {focusedGame.release_year ? ` · ${focusedGame.release_year}` : ""}
                      {formatHours(focusedGame.playtime_mins)
                        ? ` · ${formatHours(focusedGame.playtime_mins)}`
                        : ""}
                    </span>
                  </div>
                  <div className="cm-focus-actions">
                    <button
                      type="button"
                      className="cm-btn-sec sm"
                      onClick={() => setCardGameId(focusedGame.id)}
                    >
                      <PadGlyph kind={padKind} role="card" size={17} />
                      <span>GameCard</span>
                    </button>
                    <button
                      type="button"
                      className="cm-btn-pri sm"
                      disabled={busyAction === focusedGame.id}
                      onClick={() => void launchOrInstall(focusedGame)}
                    >
                      <PadGlyph kind={padKind} role="accept" size={17} />
                      <span>
                        {busyAction === focusedGame.id
                          ? "Abrindo…"
                          : focusedGame.installed !== false
                            ? "Jogar"
                            : "Instalar"}
                      </span>
                    </button>
                  </div>
                </div>
              )}
            </div>
          </div>
        )}
        </div>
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
                : activeTab === "home" && homeZone === "hub"
                  ? "Abrir seção"
                  : focusZone === "rail"
                    ? "Abrir categoria"
                    : focusedGame?.installed === false
                      ? "Instalar"
                      : "Jogar"}
          </span>
          {!guideOpen && !cardGame && activeTab !== "home" && (
            <span>
              <PadGlyph kind={padKind} role="lt" size={18} />
              <PadGlyph kind={padKind} role="rt" size={18} />
              Rolar página
            </span>
          )}
          {!guideOpen && !cardGame && !(activeTab === "home" && homeZone === "hub") && (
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
              : activeTab === "home" && homeZone === "hub"
                ? "Voltar aos jogos"
                : focusZone === "rail"
                  ? "Ir para grade"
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
                    className={`cm-guide-item ${guideFocusIdx === 1 ? "focus" : ""}`}
                    disabled={refreshingArt}
                    onMouseEnter={() => setGuideFocusIdx(1)}
                    onClick={() => activateGuideItem(1)}
                  >
                    <span>{refreshingArt ? "Atualizando tiles 1:1…" : "Atualizar Capas e Tiles 1:1"}</span>
                  </button>
                  <button
                    type="button"
                    className={`cm-guide-item primary ${guideFocusIdx === 2 ? "focus" : ""}`}
                    onMouseEnter={() => setGuideFocusIdx(2)}
                    onClick={() => activateGuideItem(2)}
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
              ) : cardGame.square_url || cardGame.cover_url ? (
                <img
                  className="cm-card-banner-img soft"
                  src={cardGame.square_url || cardGame.cover_url || ""}
                  alt=""
                />
              ) : null}
              <div className="cm-card-banner-scrim" />
              <div className="cm-card-banner-row">
                {(cardGame.square_url || cardGame.cover_url) && (
                  <div className="cm-card-mini-sq">
                    <ConsoleArt
                      squareUrl={cardGame.square_url}
                      coverUrl={cardGame.cover_url}
                      heroUrl={null}
                      alt={cardGame.name}
                      frame="square"
                      fallbackSize={22}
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
