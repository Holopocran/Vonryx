import { CSSProperties, memo, ReactNode, RefObject, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { fmt, Game, OptimizedGameProfile, Session } from "./api";

export type CardSize = "sm" | "md" | "lg";

export type VirtualFeedGroup = [string, Game[]];

type VirtualRow =
  | { kind: "header"; key: string; title: string; count: number; top: number; height: number }
  | { kind: "cards"; key: string; items: Game[]; startIdx: number; top: number; height: number };

// =========================================================================
// PREFETCH PREDITIVO DE CAPAS (FILA COM LIMITE DE CONCORRÊNCIA + DECODIFICAÇÃO)
// Carrega e decodifica capas à frente da rolagem sem competir com as capas visíveis.
// =========================================================================

const prefetchedUrls = new Set<string>();
const pendingQueue: string[] = [];
let inFlight = 0;
const MAX_PREFETCH_CONCURRENCY = 6;

function pumpPrefetchQueue() {
  while (inFlight < MAX_PREFETCH_CONCURRENCY && pendingQueue.length > 0) {
    const url = pendingQueue.shift();
    if (!url || prefetchedUrls.has(url)) continue;
    prefetchedUrls.add(url);
    if (prefetchedUrls.size > 1600) {
      // Mantém memória enxuta descartando as entradas mais antigas
      const first = prefetchedUrls.values().next().value;
      if (first) prefetchedUrls.delete(first);
    }
    inFlight++;
    const img = new Image();
    img.decoding = "async";
    const done = () => {
      inFlight = Math.max(0, inFlight - 1);
      pumpPrefetchQueue();
    };
    img.onload = () => {
      if (typeof img.decode === "function") {
        img.decode().catch(() => {}).finally(done);
      } else {
        done();
      }
    };
    img.onerror = done;
    img.src = url;
  }
}

function scheduleCoverPrefetch(urls: string[], replaceQueue = false) {
  if (replaceQueue) pendingQueue.length = 0;
  for (const url of urls) {
    if (!url || prefetchedUrls.has(url)) continue;
    if (pendingQueue.length >= 36) break;
    pendingQueue.push(url);
  }
  pumpPrefetchQueue();
}

// =========================================================================
// CÁLCULO EXATO DE COLUNAS E ALTURAS POR DENSIDADE (100% FIEL AO CSS)
// =========================================================================

function clamp(min: number, val: number, max: number): number {
  return Math.max(min, Math.min(max, val));
}

function computeGridMetrics(containerWidth: number, winWidth: number, view: "grid" | "list", cardSize: CardSize) {
  const safeW = Math.max(320, containerWidth);
  if (view === "list") {
    const cols = winWidth >= 1840 ? 2 : 1;
    const gap = cols === 2 ? 12 : 8;
    const rowHeight = 78 + gap;
    return { cols, gap, rowHeight };
  }
  const minW =
    cardSize === "sm"
      ? clamp(124, winWidth * 0.088, 152)
      : cardSize === "lg"
        ? clamp(220, winWidth * 0.16, 276)
        : clamp(164, winWidth * 0.12, 204);
  const gap = cardSize === "sm" ? 12 : cardSize === "lg" ? 20 : 16;
  const cols = Math.max(1, Math.floor((safeW + gap) / (minW + gap)));
  const cardW = (safeW - gap * (cols - 1)) / cols;
  const infoH = cardSize === "sm" ? 84 : cardSize === "lg" ? 110 : 96;
  const rowHeight = Math.round(cardW * 1.5 + infoH) + gap;
  return { cols, gap, rowHeight };
}

// =========================================================================
// CARDS MEMOIZADOS (ZERO RE-RENDER EM CARDS JÁ MONTADOS DURANTE A ROLAGEM)
// =========================================================================

export type CardRenderHelpers = {
  isGameInstalled: (g: Game) => boolean;
  gameMetaLine: (g: Game) => string;
  fmtPlaytime: (mins?: number) => string | null;
  presetName: (preset: string) => string;
  isGpuOnly: (m: Session["metrics"]) => boolean;
  gameplayStats: (m: Session["metrics"]) => { avg: number };
  icons: {
    zapXs: ReactNode;
    starXs: ReactNode;
    starFillXs: ReactNode;
  };
};

const vtId = (id: string) => `vgame_${id.replace(/[^a-zA-Z0-9]/g, "_")}`;

export type FeedWaveDir = "up" | "left" | "right";

type ItemProps = {
  g: Game;
  inst: boolean;
  live: boolean;
  opt?: OptimizedGameProfile;
  fav: boolean;
  sessionsCount: number;
  mainStat: string | null;
  highPriority: boolean;
  waveIdx: number | null;
  vtName?: string;
  onOpen: (id: string) => void;
  onToggleFav: (id: string) => void;
  helpers: CardRenderHelpers;
};

const CoverImage = memo(function CoverImage({
  src,
  className,
  highPriority,
}: {
  src: string;
  className: string;
  highPriority: boolean;
}) {
  const imgRef = useRef<HTMLImageElement>(null);
  const [loaded, setLoaded] = useState(() => prefetchedUrls.has(src));

  useLayoutEffect(() => {
    const el = imgRef.current;
    if (el && el.complete && el.naturalWidth > 0) {
      prefetchedUrls.add(src);
      setLoaded(true);
    } else if (!prefetchedUrls.has(src)) {
      setLoaded(false);
    }
  }, [src]);

  return (
    <img
      ref={imgRef}
      className={`${className} ${loaded ? "is-loaded" : "is-loading"}`}
      src={src}
      alt=""
      loading="eager"
      decoding="async"
      fetchPriority={highPriority ? "high" : "low"}
      onLoad={() => {
        prefetchedUrls.add(src);
        setLoaded(true);
      }}
      onError={() => setLoaded(true)}
    />
  );
});

const GameGridCard = memo(function GameGridCard({
  g,
  inst,
  live,
  opt,
  fav,
  sessionsCount,
  highPriority,
  waveIdx,
  vtName,
  onOpen,
  onToggleFav,
  helpers,
}: ItemProps) {
  const meta = helpers.gameMetaLine(g);
  const pt = helpers.fmtPlaytime(g.playtime_mins);
  const cardStyle: CSSProperties | undefined =
    waveIdx !== null || vtName
      ? ({
          ...(waveIdx !== null ? { "--i": waveIdx } : null),
          ...(vtName ? { viewTransitionName: vtName } : null),
        } as CSSProperties)
      : undefined;
  return (
    <div
      className={`gcard clickable ${waveIdx !== null ? "vfeed-card-wave" : ""} ${live ? "live" : ""} ${opt ? "optimized" : ""} ${!inst ? "uninstalled" : ""}`}
      style={cardStyle}
      onClick={() => onOpen(g.id)}
    >
      <div className={`cover ${g.cover_url ? "" : "fallback"} ${opt ? "has-opt" : ""}`}>
        {g.cover_url && <CoverImage src={g.cover_url} className="cover-img" highPriority={highPriority} />}
        <span className="cover-badge">{g.launcher}</span>
        {opt ? (
          <span className="cover-opt" title={`Otimizado pelo VONRYX · Perfil ${helpers.presetName(opt.preset)}`}>
            {helpers.icons.zapXs}
            {helpers.presetName(opt.preset)}
          </span>
        ) : !inst ? (
          <span className="cover-uninst">Não instalado</span>
        ) : null}
        {g.release_year && <span className="cover-year">{g.release_year}</span>}
        <button
          type="button"
          className={`cover-fav ${fav ? "on" : ""}`}
          title={fav ? "Remover dos favoritos" : "Favoritar"}
          aria-label={fav ? "Remover dos favoritos" : "Favoritar"}
          onClick={(e) => {
            e.stopPropagation();
            onToggleFav(g.id);
          }}
        >
          {fav ? helpers.icons.starFillXs : helpers.icons.starXs}
        </button>
        {!g.cover_url && <span className="cover-title">{g.name}</span>}
      </div>
      <div className="ginfo">
        <b title={g.name}>{g.name}</b>
        <span className="gmeta" title={meta || g.launcher}>
          {meta || (g.release_year ? `${g.launcher} · ${g.release_year}` : g.launcher)}
        </span>
        <small className={live ? "c-cyan" : undefined}>
          {live ? (
            <>
              <span className="live-dot" />
              Gravando agora
            </>
          ) : sessionsCount > 0 ? (
            `${sessionsCount} ${sessionsCount === 1 ? "sessão" : "sessões"}`
          ) : pt ? (
            `${pt} jogados`
          ) : inst ? (
            "Sem medições"
          ) : (
            "Disponível na conta"
          )}
        </small>
      </div>
    </div>
  );
});

const GameListRow = memo(function GameListRow({
  g,
  inst,
  live,
  opt,
  fav,
  sessionsCount,
  mainStat,
  highPriority,
  waveIdx,
  vtName,
  onOpen,
  onToggleFav,
  helpers,
}: ItemProps) {
  const meta = helpers.gameMetaLine(g);
  const pt = helpers.fmtPlaytime(g.playtime_mins);
  const cardStyle: CSSProperties | undefined =
    waveIdx !== null || vtName
      ? ({
          ...(waveIdx !== null ? { "--i": waveIdx } : null),
          ...(vtName ? { viewTransitionName: vtName } : null),
        } as CSSProperties)
      : undefined;
  return (
    <div
      className={`card grow-row clickable ${waveIdx !== null ? "vfeed-card-wave" : ""} ${live ? "live" : ""} ${opt ? "optimized" : ""} ${!inst ? "uninstalled" : ""}`}
      style={cardStyle}
      onClick={() => onOpen(g.id)}
    >
      <div className={`thumb ${g.cover_url ? "" : "fallback"}`}>
        {g.cover_url ? (
          <CoverImage src={g.cover_url} className="thumb-img" highPriority={highPriority} />
        ) : (
          <span>{g.name.slice(0, 2).toUpperCase()}</span>
        )}
      </div>
      <div className="grow">
        <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
          <b className="grow-name">{g.name}</b>
          <span className="tag">{g.launcher}</span>
          {!inst && <span className="tag">Não instalado</span>}
          {opt && (
            <span className="tag applied">
              {helpers.icons.zapXs} {helpers.presetName(opt.preset)}
            </span>
          )}
          {g.release_year && <span className="tag year">{g.release_year}</span>}
        </div>
        <div className="mut sm grow-path" title={g.exe_path || g.install_dir}>
          {meta || g.exe_path || g.install_dir || (inst ? g.launcher : `Na sua conta ${g.launcher}`)}
        </div>
      </div>
      <div className="grow-metric">
        {mainStat ? (
          <>
            <b className="c-cyan">{mainStat}</b>
            <small>
              {sessionsCount} {sessionsCount === 1 ? "sessão" : "sessões"}
            </small>
          </>
        ) : pt ? (
          <span className="grow-sess">{pt}</span>
        ) : (
          <span className="grow-sess">{inst ? "Sem medições" : "Na conta"}</span>
        )}
      </div>
      <button
        type="button"
        className="btn ghost icon-btn"
        title={fav ? "Remover dos favoritos" : "Favoritar"}
        aria-label={fav ? "Remover dos favoritos" : "Favoritar"}
        style={fav ? { color: "var(--yel)", borderColor: "rgba(250, 204, 21, 0.36)" } : undefined}
        onClick={(e) => {
          e.stopPropagation();
          onToggleFav(g.id);
        }}
      >
        {fav ? helpers.icons.starFillXs : helpers.icons.starXs}
      </button>
      {live && (
        <div className="row">
          <span className="tag auto">
            <span className="live-dot" />
            Gravando
          </span>
        </div>
      )}
    </div>
  );
});

// =========================================================================
// COMPONENTE PRINCIPAL: VIRTUALIZAÇÃO DE LINHAS + PREFETCH PREDITIVO
// =========================================================================

export function VirtualGameFeed({
  items,
  groups,
  view,
  cardSize,
  scrollRef,
  byGame,
  optimizedProfiles,
  favIds,
  liveGameName,
  onOpen,
  onToggleFav,
  helpers,
  animations = true,
  waveSeq = 0,
  waveDir = "up",
  morphGen = 0,
  enableViewTransition = true,
  showBackToTop = true,
}: {
  items: Game[];
  groups: VirtualFeedGroup[] | null;
  view: "grid" | "list";
  cardSize: CardSize;
  scrollRef: RefObject<HTMLElement | null>;
  byGame: Record<string, Session[]>;
  optimizedProfiles: Record<string, OptimizedGameProfile>;
  favIds: Set<string>;
  liveGameName: string | null;
  onOpen: (id: string) => void;
  onToggleFav: (id: string) => void;
  helpers: CardRenderHelpers;
  animations?: boolean;
  waveSeq?: number;
  waveDir?: FeedWaveDir;
  morphGen?: number;
  enableViewTransition?: boolean;
  showBackToTop?: boolean;
}) {
  const containerRef = useRef<HTMLDivElement>(null);
  const firstRowRef = useRef<HTMLDivElement>(null);
  const [dims, setDims] = useState(() => ({
    width: typeof window !== "undefined" ? Math.max(640, window.innerWidth - 312) : 1100,
    winWidth: typeof window !== "undefined" ? window.innerWidth : 1280,
    viewportH: typeof window !== "undefined" ? window.innerHeight : 780,
  }));
  const [measuredRowH, setMeasuredRowH] = useState<{ sig: string; h: number } | null>(null);
  const [winState, setWinState] = useState({
    startRow: 0,
    endRow: 12,
    inViewStart: 0,
    inViewEnd: 6,
    visibleFirstIdx: 1,
    visibleLastIdx: 24,
    showFab: false,
    dir: 1 as 1 | -1,
    fast: false,
  });

  // Controle da onda escalonada (entrada inicial, troca de aba, filtros, agrupamento e busca)
  // e revelação suave das linhas ao rolar sem conflitar com View Transitions (P/M/G, Grade<->Lista, Ordenar).
  const [waveActive, setWaveActive] = useState(animations);
  const waveTimerRef = useRef<number | null>(null);
  const prevWaveSeqRef = useRef(waveSeq);
  const prevMorphGenRef = useRef(morphGen);
  const rowRevealMapRef = useRef<Map<string, "initial" | "up" | "down">>(new Map());
  const morphSuppressRevealRef = useRef(false);

  const lastScrollRef = useRef({ top: 0, ts: 0 });
  const settleTimerRef = useRef<number | null>(null);
  const rowsRef = useRef<VirtualRow[]>([]);
  const totalGamesRef = useRef(0);
  const viewportHRef = useRef(dims.viewportH);
  viewportHRef.current = dims.viewportH;

  // Cancela qualquer onda imediatamente durante um View Transition (morphGen mudou)
  const morphJustChanged = prevMorphGenRef.current !== morphGen;
  if (morphJustChanged) {
    prevMorphGenRef.current = morphGen;
    morphSuppressRevealRef.current = true;
    rowRevealMapRef.current.clear();
  }
  const waveJustChanged = prevWaveSeqRef.current !== waveSeq;
  if (waveJustChanged) {
    prevWaveSeqRef.current = waveSeq;
    morphSuppressRevealRef.current = false;
    rowRevealMapRef.current.clear();
  }

  useLayoutEffect(() => {
    if (waveTimerRef.current) {
      window.clearTimeout(waveTimerRef.current);
      waveTimerRef.current = null;
    }
    if (!animations || morphSuppressRevealRef.current) {
      setWaveActive(false);
      return;
    }
    setWaveActive(true);
    waveTimerRef.current = window.setTimeout(() => {
      waveTimerRef.current = null;
      setWaveActive(false);
    }, 540);
    return () => {
      if (waveTimerRef.current) {
        window.clearTimeout(waveTimerRef.current);
        waveTimerRef.current = null;
      }
    };
  }, [waveSeq, animations]);

  useLayoutEffect(() => {
    if (morphGen === 0) return;
    if (waveTimerRef.current) {
      window.clearTimeout(waveTimerRef.current);
      waveTimerRef.current = null;
    }
    setWaveActive(false);
    const t = window.setTimeout(() => {
      morphSuppressRevealRef.current = false;
    }, 360);
    return () => window.clearTimeout(t);
  }, [morphGen]);

  // Mede largura útil do container e altura do viewport sem layout thrash
  useLayoutEffect(() => {
    const el = containerRef.current;
    const scroller = scrollRef.current;
    if (!el) return;
    const measure = () => {
      const w = el.clientWidth;
      const vh = scroller ? scroller.clientHeight : window.innerHeight;
      const ww = window.innerWidth;
      if (w > 0) {
        setDims((prev) =>
          Math.abs(prev.width - w) < 2 && Math.abs(prev.viewportH - vh) < 4 && prev.winWidth === ww
            ? prev
            : { width: w, winWidth: ww, viewportH: vh },
        );
      }
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    if (scroller) {
      ro.observe(scroller);
      if (scroller.firstElementChild) ro.observe(scroller.firstElementChild);
    }
    return () => ro.disconnect();
  }, [scrollRef]);

  const baseMetrics = useMemo(
    () => computeGridMetrics(dims.width, dims.winWidth, view, cardSize),
    [dims.width, dims.winWidth, view, cardSize],
  );

  const calSig = `${view}|${cardSize}|${baseMetrics.cols}|${Math.round(dims.width / 8)}`;
  const effectiveRowH = measuredRowH && measuredRowH.sig === calSig ? measuredRowH.h : baseMetrics.rowHeight;
  const headerH = 54;

  // Constrói o modelo linear de linhas virtuais (suporta lista plana E agrupada sem paginação)
  const { rows, totalHeight, totalGames } = useMemo(() => {
    const out: VirtualRow[] = [];
    let y = 0;
    let total = 0;
    const cols = baseMetrics.cols;

    if (groups && groups.length > 0) {
      for (const [heading, gItems] of groups) {
        out.push({
          kind: "header",
          key: `h:${heading}`,
          title: heading,
          count: gItems.length,
          top: y,
          height: headerH,
        });
        y += headerH;
        for (let i = 0; i < gItems.length; i += cols) {
          const slice = gItems.slice(i, i + cols);
          out.push({
            kind: "cards",
            key: `g:${heading}:${i}`,
            items: slice,
            startIdx: total,
            top: y,
            height: effectiveRowH,
          });
          y += effectiveRowH;
          total += slice.length;
        }
      }
    } else {
      for (let i = 0; i < items.length; i += cols) {
        const slice = items.slice(i, i + cols);
        out.push({
          kind: "cards",
          key: `r:${i}`,
          items: slice,
          startIdx: i,
          top: y,
          height: effectiveRowH,
        });
        y += effectiveRowH;
      }
      total = items.length;
    }

    return { rows: out, totalHeight: Math.max(0, y - baseMetrics.gap), totalGames: total };
  }, [items, groups, baseMetrics.cols, baseMetrics.gap, effectiveRowH]);

  rowsRef.current = rows;
  totalGamesRef.current = totalGames;

  const computeWindowForScroll = useCallback((sTop: number, relTop: number, dir: 1 | -1, fast: boolean) => {
    const curRows = rowsRef.current;
    const n = curRows.length;
    const tot = totalGamesRef.current;
    if (n === 0) {
      return {
        startRow: 0,
        endRow: -1,
        inViewStart: 0,
        inViewEnd: -1,
        visibleFirstIdx: 0,
        visibleLastIdx: 0,
        showFab: false,
        dir,
        fast,
      };
    }
    const viewTop = relTop;
    const viewBottom = viewTop + viewportHRef.current;

    let lo = 0;
    let hi = n - 1;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (curRows[mid].top + curRows[mid].height < viewTop) lo = mid + 1;
      else hi = mid;
    }
    const ivStart = lo;

    lo = ivStart;
    hi = n - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (curRows[mid].top <= viewBottom) lo = mid;
      else hi = mid - 1;
    }
    const ivEnd = lo;

    // Overscan assimétrico: mais linhas adiante na direção da rolagem
    const overBefore = dir < 0 ? 5 : 3;
    const overAfter = dir > 0 ? 6 : 3;
    const sRow = Math.max(0, ivStart - overBefore);
    const eRow = Math.min(n - 1, ivEnd + overAfter);

    let firstIdx = 1;
    let lastIdx = tot;
    for (let i = ivStart; i <= ivEnd; i++) {
      const r = curRows[i];
      if (r.kind === "cards") {
        firstIdx = r.startIdx + 1;
        break;
      }
    }
    for (let i = ivEnd; i >= ivStart; i--) {
      const r = curRows[i];
      if (r.kind === "cards") {
        lastIdx = r.startIdx + r.items.length;
        break;
      }
    }

    return {
      startRow: sRow,
      endRow: eRow,
      inViewStart: ivStart,
      inViewEnd: ivEnd,
      visibleFirstIdx: firstIdx,
      visibleLastIdx: lastIdx,
      showFab: sTop > 480,
      dir,
      fast,
    };
  }, []);

  const syncWindowNow = useCallback(
    (forceSettle = false) => {
      const scroller = scrollRef.current;
      const container = containerRef.current;
      if (!scroller || !container) return;
      const now = performance.now();
      const sTop = scroller.scrollTop;
      const dt = Math.max(8, now - lastScrollRef.current.ts);
      const dy = sTop - lastScrollRef.current.top;
      const speed = forceSettle ? 0 : Math.abs(dy) / (dt / 1000);
      const dir: 1 | -1 = dy < -2 ? -1 : dy > 2 ? 1 : 1;
      lastScrollRef.current = { top: sTop, ts: now };

      const feedTop = container.getBoundingClientRect().top - scroller.getBoundingClientRect().top + sTop;
      const relTop = Math.max(0, sTop - feedTop);
      const fast = !forceSettle && speed > 2800;

      const next = computeWindowForScroll(sTop, relTop, dir, fast);
      setWinState((prev) =>
        prev.startRow === next.startRow &&
        prev.endRow === next.endRow &&
        prev.inViewStart === next.inViewStart &&
        prev.inViewEnd === next.inViewEnd &&
        prev.showFab === next.showFab &&
        prev.fast === next.fast &&
        prev.dir === next.dir
          ? prev
          : next,
      );

      if (fast) {
        if (settleTimerRef.current) window.clearTimeout(settleTimerRef.current);
        settleTimerRef.current = window.setTimeout(() => syncWindowNow(true), 100);
      }
    },
    [scrollRef, computeWindowForScroll],
  );

  // Sincroniza a janela antes da pintura (garante snapshot perfeito em View Transitions e troca de filtros)
  useLayoutEffect(() => {
    syncWindowNow(true);
  }, [syncWindowNow, rows, dims.viewportH, waveSeq, morphGen]);

  // Reconcilia a janela SOMENTE quando o índice de linhas visíveis muda (0 re-renders no meio da linha!)
  useEffect(() => {
    const scroller = scrollRef.current;
    if (!scroller) return;
    let raf = 0;
    const onScroll = () => {
      if (!raf) {
        raf = requestAnimationFrame(() => {
          raf = 0;
          syncWindowNow(false);
        });
      }
    };
    scroller.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      scroller.removeEventListener("scroll", onScroll);
      if (raf) cancelAnimationFrame(raf);
      if (settleTimerRef.current) window.clearTimeout(settleTimerRef.current);
    };
  }, [scrollRef, syncWindowNow]);

  const startRow = Math.min(winState.startRow, Math.max(0, rows.length - 1));
  const endRow = rows.length === 0 ? -1 : Math.min(winState.endRow, rows.length - 1);
  const { inViewStart, inViewEnd, visibleFirstIdx, visibleLastIdx } = winState;

  // Calibração automática da altura real da linha após renderizar a 1ª linha de cards
  useLayoutEffect(() => {
    const el = firstRowRef.current;
    if (!el) return;
    const h = Math.round(el.getBoundingClientRect().height) + baseMetrics.gap;
    if (h > 40 && Math.abs(h - effectiveRowH) > 2) {
      setMeasuredRowH({ sig: calSig, h });
    }
  }, [calSig, effectiveRowH, baseMetrics.gap, startRow, endRow]);

  // Prefetch preditivo das próximas 5 linhas à frente do overscan (pausado durante drag ultrarrápido)
  useEffect(() => {
    if (winState.fast || rows.length === 0) return;
    const urls: string[] = [];
    if (winState.dir >= 0) {
      const pfStart = Math.min(rows.length, endRow + 1);
      const pfEnd = Math.min(rows.length - 1, endRow + 5);
      for (let i = pfStart; i <= pfEnd; i++) {
        const r = rows[i];
        if (r.kind === "cards") {
          for (const g of r.items) if (g.cover_url) urls.push(g.cover_url);
        }
      }
    } else {
      const pfStart = Math.max(0, startRow - 5);
      const pfEnd = Math.max(-1, startRow - 1);
      for (let i = pfEnd; i >= pfStart; i--) {
        const r = rows[i];
        if (r.kind === "cards") {
          for (const g of r.items) if (g.cover_url) urls.push(g.cover_url);
        }
      }
    }
    if (urls.length > 0) {
      scheduleCoverPrefetch(urls, true);
    }
  }, [rows, startRow, endRow, winState.dir, winState.fast]);

  const scrollToTop = useCallback(() => {
    const scroller = scrollRef.current;
    if (!scroller) return;
    scroller.scrollTo({ top: 0, behavior: animations ? "smooth" : "auto" });
  }, [scrollRef, animations]);

  const visibleRows = endRow >= startRow ? rows.slice(startRow, endRow + 1) : [];

  // Limpa chaves desmontadas do mapa de revelação para que linhas que saírem do overscan voltem a animar suavemente
  useEffect(() => {
    const map = rowRevealMapRef.current;
    if (map.size === 0) return;
    const mounted = new Set<string>();
    for (let i = startRow; i <= endRow; i++) {
      const r = rows[i];
      if (r) mounted.add(r.key);
    }
    for (const k of map.keys()) {
      if (!mounted.has(k)) map.delete(k);
    }
  }, [rows, startRow, endRow]);

  const topPad = visibleRows.length > 0 ? visibleRows[0].top : 0;
  const lastRendered = visibleRows.length > 0 ? visibleRows[visibleRows.length - 1] : null;
  const bottomPad = lastRendered
    ? Math.max(0, totalHeight - (lastRendered.top + lastRendered.height - baseMetrics.gap))
    : 0;

  const rowGridStyle: CSSProperties = {
    gridTemplateColumns: `repeat(${baseMetrics.cols}, minmax(0, 1fr))`,
    gap: `${baseMetrics.gap}px`,
  };

  let attachedMeasureRef = false;
  let inViewCardOrd = 0;
  const usedVtNames = new Set<string>();
  const isWaveOn = animations && (waveActive || waveJustChanged) && !morphSuppressRevealRef.current;
  const showFab = showBackToTop && totalGames > 24 && winState.showFab;

  return (
    <div ref={containerRef} className={`vfeed ${view === "grid" ? `vfeed-grid size-${cardSize}` : "vfeed-list"}`}>
      {topPad > 0 && <div className="vfeed-spacer" style={{ height: topPad }} aria-hidden="true" />}

      <div
        key={`w-${waveSeq}`}
        className={`vfeed-window${isWaveOn ? ` vfeed-wave dir-${waveDir}` : ""}`}
        style={{ gap: `${baseMetrics.gap}px` }}
      >
        {visibleRows.map((row, localIdx) => {
          const absIdx = startRow + localIdx;
          const isInView = absIdx >= inViewStart && absIdx <= inViewEnd;

          let rowRevealClass = "";
          if (isInView) {
            if (isWaveOn || !animations || morphSuppressRevealRef.current || winState.fast) {
              if (!rowRevealMapRef.current.has(row.key)) {
                rowRevealMapRef.current.set(row.key, "initial");
              }
            } else {
              let mode = rowRevealMapRef.current.get(row.key);
              if (!mode) {
                mode = winState.dir < 0 ? "down" : "up";
                rowRevealMapRef.current.set(row.key, mode);
              }
              if (mode === "up") rowRevealClass = " vfeed-row-reveal reveal-up";
              else if (mode === "down") rowRevealClass = " vfeed-row-reveal reveal-down";
            }
          }

          if (row.kind === "header") {
            const headWaveIdx = isWaveOn && isInView ? Math.min(inViewCardOrd, 14) : null;
            return (
              <div
                key={row.key}
                className={`lib-group-head vfeed-group-head${headWaveIdx !== null ? " vfeed-card-wave" : ""}${rowRevealClass}`}
                style={headWaveIdx !== null ? ({ "--i": headWaveIdx } as CSSProperties) : undefined}
              >
                <b>{row.title}</b>
                <span>{fmt(row.count)}</span>
              </div>
            );
          }

          const shouldMeasure = !attachedMeasureRef;
          if (shouldMeasure) attachedMeasureRef = true;

          return (
            <div
              key={row.key}
              ref={shouldMeasure ? firstRowRef : undefined}
              className={`${view === "grid" ? `games size-${cardSize} vfeed-row` : "games-list vfeed-row"}${rowRevealClass}`}
              style={rowGridStyle}
            >
              {row.items.map((g) => {
                const inst = helpers.isGameInstalled(g);
                const live = liveGameName === g.name;
                const opt = inst ? optimizedProfiles[g.id] : undefined;
                const fav = favIds.has(g.id);
                const gSess = byGame[g.id] || [];
                const last = gSess[0]?.metrics;
                const mainStat =
                  view === "list" && last
                    ? helpers.isGpuOnly(last)
                      ? `${fmt(last.gpu_busy_pct!, 1)}% GPU`
                      : `${fmt(helpers.gameplayStats(last).avg, 1)} FPS`
                    : null;

                let waveIdx: number | null = null;
                let vtName: string | undefined;
                if (isInView) {
                  const ord = inViewCardOrd++;
                  if (isWaveOn && ord < 28) {
                    waveIdx = Math.min(ord, 14);
                  }
                  if (animations && enableViewTransition && ord < 24) {
                    const candidate = vtId(g.id);
                    if (!usedVtNames.has(candidate)) {
                      usedVtNames.add(candidate);
                      vtName = candidate;
                    }
                  }
                }

                return view === "grid" ? (
                  <GameGridCard
                    key={g.id}
                    g={g}
                    inst={inst}
                    live={live}
                    opt={opt}
                    fav={fav}
                    sessionsCount={gSess.length}
                    mainStat={null}
                    highPriority={isInView}
                    waveIdx={waveIdx}
                    vtName={vtName}
                    onOpen={onOpen}
                    onToggleFav={onToggleFav}
                    helpers={helpers}
                  />
                ) : (
                  <GameListRow
                    key={g.id}
                    g={g}
                    inst={inst}
                    live={live}
                    opt={opt}
                    fav={fav}
                    sessionsCount={gSess.length}
                    mainStat={mainStat}
                    highPriority={isInView}
                    waveIdx={waveIdx}
                    vtName={vtName}
                    onOpen={onOpen}
                    onToggleFav={onToggleFav}
                    helpers={helpers}
                  />
                );
              })}
            </div>
          );
        })}
      </div>

      {bottomPad > 0 && <div className="vfeed-spacer" style={{ height: bottomPad }} aria-hidden="true" />}

      {showFab && (
        <button
          type="button"
          className="lib-scroll-fab"
          onClick={scrollToTop}
          title="Voltar ao topo da biblioteca"
          aria-label="Voltar ao topo da biblioteca"
        >
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
            <path d="M8 12.5V3.5M4 7.25L8 3.25l4 4" />
          </svg>
          <span>Topo</span>
          <em className="mono">
            {fmt(Math.max(1, visibleFirstIdx))}–{fmt(Math.min(totalGames, visibleLastIdx))} / {fmt(totalGames)}
          </em>
        </button>
      )}
    </div>
  );
}
