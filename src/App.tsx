import { CSSProperties, ReactNode, RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal, flushSync } from "react-dom";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api, fmt, formatUpdateLabel, formatVersionBuild, CaptureStatus, Check, Config, Diagnosis, Game, GameMetadataInput, GameOptimizationPlan, LibraryIntegrationsConfig, MetadataCandidate, MetadataSourcesConfig, Metrics, normalizeTheme, OptimizedGameProfile, OverlayConfig, OverlayPosition, OverlayStyle, Session, StoreConnectorEvent, StoreConnectorStatus, ThemeId, TweakBackup, UpdateStatus } from "./api";
import { MonolithLoader, MonolithMark, SplashScreen, ThemeContext } from "./MonolithMark";
import { exportFpsShareCard } from "./shareCard";
import "./App.css";

type Page = "painel" | "diagnostico" | "jogos" | "sessoes" | "config";

const Icons: Record<Page, ReactNode> = {
  painel: (
    <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5">
      <rect x="2.5" y="2.5" width="6" height="6" rx="1.4" />
      <rect x="11.5" y="2.5" width="6" height="6" rx="1.4" />
      <rect x="2.5" y="11.5" width="6" height="6" rx="1.4" />
      <rect x="11.5" y="11.5" width="6" height="6" rx="1.4" />
    </svg>
  ),
  diagnostico: (
    <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
      <path d="M2.5 10h3l2-5.5 3.5 11 2.2-5.5H17.5" />
    </svg>
  ),
  jogos: (
    <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round">
      <path d="M5.5 4.2L15.8 10 5.5 15.8V4.2z" />
    </svg>
  ),
  sessoes: (
    <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round">
      <path d="M3.5 15.5V10.5M8 15.5V6.5M12.5 15.5V9M17 15.5V4.5" />
    </svg>
  ),
  config: (
    <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round">
      <path d="M3 5.5h14M3 10h14M3 14.5h14" />
      <circle cx="7" cy="5.5" r="1.8" fill="var(--bg-chrome)" />
      <circle cx="13" cy="10" r="1.8" fill="var(--bg-chrome)" />
      <circle cx="8.5" cy="14.5" r="1.8" fill="var(--bg-chrome)" />
    </svg>
  ),
};

const Ui = {
  zap: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M9 1.75L3.5 9h4.25L7 14.25 12.5 7H8.25L9 1.75z" />
    </svg>
  ),
  zapXs: (
    <svg className="ui-ic xs" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M9 1.75L3.5 9h4.25L7 14.25 12.5 7H8.25L9 1.75z" />
    </svg>
  ),
  check: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M3.25 8.5l3 3 6.5-6.5" />
    </svg>
  ),
  checkXs: (
    <svg className="ui-ic xs" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M3.25 8.5l3 3 6.5-6.5" />
    </svg>
  ),
  alert: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M8 5v3.5M8 11.25h.01" />
      <circle cx="8" cy="8" r="6" />
    </svg>
  ),
  info: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <circle cx="8" cy="8" r="6" />
      <path d="M8 7.5V11M8 5.25h.01" />
    </svg>
  ),
  starXs: (
    <svg className="ui-ic xs" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M8 2.2l1.8 3.65 4.02.58-2.91 2.84.69 4.01L8 11.38l-3.6 1.9.69-4.01-2.91-2.84 4.02-.58L8 2.2z" />
    </svg>
  ),
  starFillXs: (
    <svg className="ui-ic xs" viewBox="0 0 16 16" fill="currentColor" stroke="currentColor" strokeWidth="1.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M8 2.2l1.8 3.65 4.02.58-2.91 2.84.69 4.01L8 11.38l-3.6 1.9.69-4.01-2.91-2.84 4.02-.58L8 2.2z" />
    </svg>
  ),
  filter: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M2.25 3.5h11.5L9.5 8.5v4l-3 1.25V8.5L2.25 3.5z" />
    </svg>
  ),
  download: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M8 2.5v8M4.75 7.5L8 10.75 11.25 7.5M2.75 13h10.5" />
    </svg>
  ),
  eyeOff: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M2.25 2.25l11.5 11.5M6.7 6.7a2 2 0 002.6 2.6M4.1 4.8C2.9 5.7 2.1 7 1.75 8c1 2.6 3.4 4.25 6.25 4.25 1.1 0 2.15-.25 3.05-.7M14.25 8c-.6-1.5-1.7-2.75-3.1-3.45A6.7 6.7 0 008 3.75" />
    </svg>
  ),
  refresh: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M13.25 8a5.25 5.25 0 11-1.54-3.71L13.25 5.8M13.25 2.75V5.8H10.2" />
    </svg>
  ),
  arrowLeft: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M12.5 8h-9M7 4.25L3.25 8 7 11.75" />
    </svg>
  ),
  arrowRight: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M3.5 8h9M9 4.25L12.75 8 9 11.75" />
    </svg>
  ),
  chevronDown: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M4.25 6.25L8 10l3.75-3.75" />
    </svg>
  ),
  close: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden="true">
      <path d="M4.25 4.25l7.5 7.5M11.75 4.25l-7.5 7.5" />
    </svg>
  ),
  plus: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden="true">
      <path d="M8 3.25v9.5M3.25 8h9.5" />
    </svg>
  ),
  play: (
    <svg className="ui-ic xs" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
      <path d="M4 2.8L13 8 4 13.2V2.8z" />
    </svg>
  ),
  external: (
    <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M9.5 2.5h4v4M13.5 2.5L7.5 8.5M12 9.5v3a1 1 0 01-1 1H3.5a1 1 0 01-1-1V5a1 1 0 011-1h3" />
    </svg>
  ),
  corner: (pos: OverlayPosition) => {
    const cx = pos.endsWith("left") ? 5.25 : 10.75;
    const cy = pos.startsWith("top") ? 5.25 : 10.75;
    return (
      <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden="true">
        <rect x="2.25" y="2.25" width="11.5" height="11.5" rx="2" />
        <rect x={cx - 1.5} y={cy - 1.5} width="3" height="3" rx="0.75" fill="currentColor" stroke="none" />
      </svg>
    );
  },
};

const NAV: { id: Page; label: string }[] = [
  { id: "jogos", label: "Jogos" },
  { id: "painel", label: "Painel" },
  { id: "diagnostico", label: "Diagnóstico" },
  { id: "sessoes", label: "Sessões" },
  { id: "config", label: "Ajustes" },
];

const scoreColor = (s: number) => (s >= 85 ? "var(--grn)" : s >= 65 ? "var(--yel)" : "var(--red)");
const scoreTag = (s: number) => (s >= 85 ? "Otimizado" : s >= 65 ? "Pode melhorar" : "Atenção");
const stagger = (i: number): CSSProperties => ({ "--i": Math.min(i, 10) } as CSSProperties);
const vtId = (id: string) => `vgame_${id.replace(/[^a-zA-Z0-9]/g, "_")}`;
const isGpuOnly = (m: Metrics) => m.avg_fps <= 0 && m.gpu_busy_pct != null;

type GameplayStats = {
  avg: number;
  min: number;
  max: number;
  filtered: number[];
  trimmed: boolean;
};

/** Filtra telas de loading e picos de menu 2D (ex.: 300-440 FPS no menu vs. 30 FPS in-game). */
function gameplayStats(m: Metrics): GameplayStats {
  const tl = m.timeline || [];
  const core = tl.length >= 5 ? tl.slice(1, -1) : tl;
  const pos = core.filter((v) => v > 0);
  if (pos.length < 3) {
    const avg = m.gameplay_avg_fps ?? m.avg_fps;
    return {
      avg,
      min: m.min_fps ?? (pos.length ? Math.min(...pos) : m.low1_fps || avg),
      max: m.max_fps ?? (pos.length ? Math.max(...pos) : avg),
      filtered: tl,
      trimmed: false,
    };
  }
  const sorted = [...pos].sort((a, b) => a - b);
  const med = sorted[Math.floor(sorted.length / 2)];
  const ceiling = Math.max(med * 1.85, med + 25);
  const floor = med >= 15 ? Math.min(med * 0.25, 8) : 0;
  const inGame = core.filter((v) => v > floor && v <= ceiling);
  const sample = inGame.length >= 3 ? inGame : pos;
  const trimmed = inGame.length >= 3 && inGame.length < core.length;
  const avg = Number((sample.reduce((a, b) => a + b, 0) / sample.length).toFixed(1));
  const min = Math.min(...sample);
  const max = Math.max(...sample);
  return {
    avg: m.gameplay_avg_fps ?? avg,
    min: m.min_fps ?? min,
    max: m.max_fps ?? max,
    filtered: sample,
    trimmed,
  };
}

function formatSavedSession(s: Session): string {
  const m = s.metrics;
  if (isGpuOnly(m)) {
    const parts = [
      m.gpu_busy_pct != null ? `GPU ${fmt(m.gpu_busy_pct, 1)}%` : null,
      m.cpu_avg_pct != null ? `CPU ${fmt(m.cpu_avg_pct, 1)}%` : null,
      m.vram_max_gb != null ? `VRAM ${fmt(m.vram_max_gb, 2)} GB` : null,
    ].filter(Boolean);
    return `Sessão salva (anti-cheat): ${s.game_name} — ${parts.join(" · ")}`;
  }
  return `Sessão salva: ${s.game_name} — ${fmt(m.avg_fps, 1)} FPS médio · 1% low ${fmt(m.low1_fps, 1)}`;
}

/** Extrai até `max` destaques limpos das notas da release (removendo markdown de títulos/negrito/código). */
function extractReleaseHighlights(notes?: string | null, max = 3): string[] {
  if (!notes) return [];
  const items: string[] = [];
  for (const rawLine of notes.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) continue;
    const stripped = line
      .replace(/^[-*•]\s+/, "")
      .replace(/\*\*(.*?)\*\*/g, "$1")
      .replace(/`([^`]+)`/g, "$1")
      .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
      .trim();
    if (stripped.length < 6) continue;
    items.push(stripped.length > 140 ? `${stripped.slice(0, 137)}…` : stripped);
    if (items.length >= max) break;
  }
  return items;
}

type DocWithVT = Document & {
  startViewTransition?: (cb: () => void) => { finished: Promise<void> };
};

const DEFAULT_OVERLAY: OverlayConfig = {
  enabled: true,
  style: "02",
  position: "top-left",
  opacity: 92,
  scale: 100,
  show_gpu_details: true,
  show_cpu_details: true,
  show_ram: true,
  show_frametime_graph: true,
  show_api: true,
  rtss_bridge: false,
};

const DEFAULT_METADATA_SOURCES: MetadataSourcesConfig = {
  steam: true,
  xbox: true,
  gog: true,
  launchbox: true,
  cheapshark: true,
  steamgriddb_key: "",
  rawg_key: "",
};

const DEFAULT_LIBRARY_INTEGRATIONS: LibraryIntegrationsConfig = {
  import_uninstalled: true,
  steam: true,
  epic: true,
  gog: true,
  ea: true,
  ubisoft: true,
  xbox: true,
  battlenet: true,
  riot: true,
  amazon: true,
  itch: true,
  rockstar: true,
  minecraft: true,
  emulators: true,
  custom_scan_dirs: [],
  sync_gog_galaxy: true,
  sync_playnite: true,
  steam_id: "",
  steam_api_key: "",
};

const normSearch = (s: string) =>
  s
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase();

function matchesGameQuery(g: Game, termNorm: string): boolean {
  if (!termNorm) return true;
  const hay = normSearch(
    `${g.name} ${g.launcher} ${g.developer || ""} ${(g.genres || []).join(" ")} ${g.release_year || ""} ${g.install_dir || ""}`,
  );
  return hay.includes(termNorm);
}

const isGameInstalled = (g: Game) => g.installed !== false;

function readIdSet(key: string): Set<string> {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return new Set();
    const arr = JSON.parse(raw);
    return Array.isArray(arr) ? new Set(arr.filter((x): x is string => typeof x === "string")) : new Set();
  } catch {
    return new Set();
  }
}

function writeIdSet(key: string, set: Set<string>) {
  try {
    localStorage.setItem(key, JSON.stringify([...set]));
  } catch {
    // ignore quota errors
  }
}

/** Rolagem inercial suave calibrada ao intervalo real do monitor (60–360+ Hz, inclusive 200 Hz) com respeito a scrollbars e containers internos. */
function useSmoothScroll(ref: RefObject<HTMLElement | null>, enabled: boolean) {
  useEffect(() => {
    const el = ref.current;
    if (!el || !enabled) return;

    let rafId: number | null = null;
    let target = el.scrollTop;
    let current = el.scrollTop;
    let lastTs = 0;
    let lastApplied = el.scrollTop;
    // Mede automaticamente o intervalo real de quadro do monitor (ex.: ~5 ms em 200 Hz) para zero salto no 1º frame
    let measuredFrameDt = 1 / 120;

    const stop = () => {
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
      lastTs = 0;
    };

    const hasNestedScroll = (node: HTMLElement | null): boolean => {
      let cur = node;
      while (cur && cur !== el) {
        if (cur.scrollHeight > cur.clientHeight + 2) {
          const ov = window.getComputedStyle(cur).overflowY;
          if (ov === "auto" || ov === "scroll") return true;
        }
        cur = cur.parentElement;
      }
      return false;
    };

    const step = (ts: number) => {
      const dt = lastTs ? Math.min(0.05, Math.max(0.001, (ts - lastTs) / 1000)) : measuredFrameDt;
      if (lastTs && dt >= 0.002 && dt <= 0.025) {
        measuredFrameDt = measuredFrameDt * 0.8 + dt * 0.2;
      }
      lastTs = ts;
      const maxScroll = Math.max(0, el.scrollHeight - el.clientHeight);
      target = Math.max(0, Math.min(maxScroll, target));
      const diff = target - current;
      if (Math.abs(diff) < 0.2) {
        current = target;
        lastApplied = target;
        el.scrollTop = target;
        stop();
        return;
      }
      const ease = 1 - Math.exp(-15 * dt);
      current += diff * ease;
      lastApplied = current;
      el.scrollTop = current;
      rafId = requestAnimationFrame(step);
    };

    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.shiftKey || e.metaKey || e.defaultPrevented) return;
      if (Math.abs(e.deltaY) < Math.abs(e.deltaX)) return;
      if (hasNestedScroll(e.target as HTMLElement | null)) return;
      const maxScroll = Math.max(0, el.scrollHeight - el.clientHeight);
      if (maxScroll <= 0) return;

      e.preventDefault();
      const rawDelta =
        e.deltaMode === 1
          ? e.deltaY * 34
          : e.deltaMode === 2
            ? e.deltaY * el.clientHeight * 0.85
            : e.deltaY;

      if (rafId === null) {
        current = el.scrollTop;
        target = el.scrollTop;
      }
      target = Math.max(0, Math.min(maxScroll, target + rawDelta * 1.08));
      if (rafId === null) {
        lastTs = 0;
        rafId = requestAnimationFrame(step);
      }
    };

    const onScroll = () => {
      // Se o usuário arrastou a barra, usou teclado ou trocou de tela, sincroniza e encerra a inércia
      if (rafId === null || Math.abs(el.scrollTop - lastApplied) > 3) {
        stop();
        current = el.scrollTop;
        target = el.scrollTop;
        lastApplied = el.scrollTop;
      }
    };

    el.addEventListener("wheel", onWheel, { passive: false });
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => {
      stop();
      el.removeEventListener("wheel", onWheel);
      el.removeEventListener("scroll", onScroll);
    };
  }, [ref, enabled]);
}

const OVERLAY_STYLES: { id: OverlayStyle; name: string; tag: string; desc: string }[] = [
  { id: "01", name: "Laser Pill", tag: "Ultra-slim", desc: "Pílula fina de 1 linha no canto com FPS, 1% Low, frametime e GPU" },
  { id: "02", name: "Telemetry Strip", tag: "Equilibrado", desc: "Barra compacta com FPS, 1% Low, sensores e gráfico de frametime" },
  { id: "03", name: "Cockpit Card", tag: "Entusiasta", desc: "HUD vertical completo com 1%/0,1% Low, temp/watts, RAM e stutters" },
  { id: "04", name: "Stealth Floating", tag: "Zero caixa", desc: "Sem fundo nem borda — apenas números nítidos sobre o jogo" },
  { id: "05", name: "Dynamic Pulse Dock", tag: "Inteligente", desc: "Discreto no dia a dia e expande alerta ao detectar stutter" },
  { id: "06", name: "Pro Telemetry", tag: "Afterburner", desc: "Linhas técnicas completas com GPU °C/MHz/W, VRAM, CPU, RAM, API e gráfico" },
];

const OVERLAY_POSITIONS: { id: OverlayPosition; label: string }[] = [
  { id: "top-left", label: "Topo esq." },
  { id: "top-right", label: "Topo dir." },
  { id: "bottom-left", label: "Base esq." },
  { id: "bottom-right", label: "Base dir." },
];

export default function App() {
  const [page, setPage] = useState<Page>("jogos");
  const [selectedGameId, setSelectedGameId] = useState<string | null>(null);
  const [diag, setDiag] = useState<Diagnosis | null>(null);
  const [diagBusy, setDiagBusy] = useState(false);
  const [appliedTweaks, setAppliedTweaks] = useState<TweakBackup[]>([]);
  const [tweakBusy, setTweakBusy] = useState<string | null>(null);
  const [optimizedProfiles, setOptimizedProfiles] = useState<Record<string, OptimizedGameProfile>>({});
  const [games, setGames] = useState<Game[]>([]);
  const [favIds, setFavIds] = useState<Set<string>>(() => readIdSet("vonryx-fav-games"));
  const [hiddenIds, setHiddenIds] = useState<Set<string>>(() => readIdSet("vonryx-hidden-games"));
  const [sessions, setSessions] = useState<Session[]>([]);
  const [cap, setCap] = useState<CaptureStatus | null>(null);
  const [cfg, setCfg] = useState<Config>(() => ({
    auto_monitor: true,
    user_name: "",
    animations: true,
    theme: "purple-orange",
    overlay: DEFAULT_OVERLAY,
    metadata_sources: DEFAULT_METADATA_SOURCES,
    library_integrations: DEFAULT_LIBRARY_INTEGRATIONS,
  }));

  const toggleFav = useCallback((id: string) => {
    setFavIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      writeIdSet("vonryx-fav-games", next);
      return next;
    });
  }, []);

  const toggleHidden = useCallback((id: string) => {
    setHiddenIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      writeIdSet("vonryx-hidden-games", next);
      return next;
    });
  }, []);
  const [toast, setToast] = useState<{ msg: string; err?: boolean } | null>(null);
  const [splash, setSplash] = useState<"in" | "out" | "gone">("in");
  const [upd, setUpd] = useState<UpdateStatus | null>(null);
  const [updDismissed, setUpdDismissed] = useState(false);
  const [installingUpd, setInstallingUpd] = useState(false);
  const [stoppingCap, setStoppingCap] = useState(false);

  const mainRef = useRef<HTMLElement>(null);
  const navRef = useRef<HTMLElement>(null);
  const gamesScrollRef = useRef(0);
  const restoreGamesScrollRef = useRef(false);
  const navStateRef = useRef<{ page: Page; gameId: string | null }>({ page: "jogos", gameId: null });
  navStateRef.current = { page, gameId: selectedGameId };

  const animations = cfg.animations ?? true;
  const activeTheme: ThemeId = normalizeTheme(cfg.theme);
  const isLibraryView = page === "jogos" && !selectedGameId;

  useSmoothScroll(mainRef, animations);
  useSmoothScroll(navRef, animations);

  useEffect(() => {
    document.documentElement.dataset.theme = activeTheme;
    localStorage.setItem("vonryx-theme", activeTheme);
  }, [activeTheme]);

  const navigate = useCallback((nextPage: Page, nextGameId: string | null = null) => {
    const cur = navStateRef.current;
    if (cur.page === nextPage && cur.gameId === nextGameId) return;
    if (cur.page === "jogos" && !cur.gameId && mainRef.current) {
      gamesScrollRef.current = mainRef.current.scrollTop;
    }
    restoreGamesScrollRef.current = cur.page === "jogos" && !!cur.gameId && nextPage === "jogos" && !nextGameId;
    setPage(nextPage);
    setSelectedGameId(nextGameId);
    window.history.pushState({ page: nextPage, gameId: nextGameId }, "");
  }, []);

  // Scroll ao topo ao abrir qualquer jogo ou aba (e restaura posição ao voltar para Jogos)
  useEffect(() => {
    const el = mainRef.current;
    if (!el) return;
    if (page === "jogos" && !selectedGameId && restoreGamesScrollRef.current) {
      restoreGamesScrollRef.current = false;
      requestAnimationFrame(() => {
        if (mainRef.current) mainRef.current.scrollTop = gamesScrollRef.current;
      });
    } else {
      el.scrollTop = 0;
    }
  }, [page, selectedGameId]);

  // Suporte nativo ao botão Voltar/Avançar do mouse (XBUTTON1/2) e Alt+Setas sem disparo duplo
  useEffect(() => {
    window.history.replaceState({ page: "jogos", gameId: null }, "");
    let popSeq = 0;
    const onPop = (e: PopStateEvent) => {
      popSeq++;
      const st = (e.state as { page?: Page; gameId?: string | null } | null) ?? { page: "jogos", gameId: null };
      const nextPage = st.page ?? "jogos";
      const nextGame = st.gameId ?? null;
      const cur = navStateRef.current;
      restoreGamesScrollRef.current = cur.page === "jogos" && !!cur.gameId && nextPage === "jogos" && !nextGame;
      setPage(nextPage);
      setSelectedGameId(nextGame);
    };
    const ensureNav = (dir: "back" | "forward") => {
      const before = popSeq;
      setTimeout(() => {
        if (popSeq === before) {
          if (dir === "back") window.history.back();
          else window.history.forward();
        }
      }, 30);
    };
    const onMouseUp = (e: MouseEvent) => {
      if (e.button === 3) {
        e.preventDefault();
        ensureNav("back");
      } else if (e.button === 4) {
        e.preventDefault();
        ensureNav("forward");
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "BrowserBack" || (e.altKey && e.key === "ArrowLeft")) {
        e.preventDefault();
        ensureNav("back");
      } else if (e.key === "BrowserForward" || (e.altKey && e.key === "ArrowRight")) {
        e.preventDefault();
        ensureNav("forward");
      } else if (e.key === "Escape" && !e.defaultPrevented) {
        const tag = (document.activeElement?.tagName || "").toLowerCase();
        if (tag === "input" || tag === "textarea" || tag === "select") return;
        if (document.querySelector(".modal-bg, .modal-backdrop")) return;
        if (navStateRef.current.page === "jogos" && navStateRef.current.gameId) {
          e.preventDefault();
          ensureNav("back");
        }
      }
    };
    window.addEventListener("popstate", onPop);
    window.addEventListener("mouseup", onMouseUp);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("popstate", onPop);
      window.removeEventListener("mouseup", onMouseUp);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  const toastTimerRef = useRef<number | null>(null);
  const notify = useCallback((msg: string, err = false) => {
    setToast({ msg, err });
    if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
    toastTimerRef.current = window.setTimeout(() => setToast(null), 5000);
  }, []);

  const saveConfig = async (next: Config) => {
    setCfg(next);
    try {
      await api.setConfig(next);
    } catch (e) {
      notify(String(e), true);
    }
  };

  const runDiag = async () => {
    setDiagBusy(true);
    try {
      const [d, applied] = await Promise.all([api.runDiagnosis(), api.listAppliedTweaks()]);
      setDiag(d);
      setAppliedTweaks(applied);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setDiagBusy(false);
    }
  };

  const applyTweak = async (id: string) => {
    setTweakBusy(id);
    try {
      const res = await api.applyTweak(id);
      setDiag(res.diagnosis);
      setAppliedTweaks(res.applied);
      notify(res.message);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setTweakBusy(null);
    }
  };

  const applyAllTweaks = async () => {
    setTweakBusy("all");
    try {
      const res = await api.applyAllSafeTweaks();
      setDiag(res.diagnosis);
      setAppliedTweaks(res.applied);
      notify(res.message);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setTweakBusy(null);
    }
  };

  const revertTweak = async (id: string) => {
    setTweakBusy(`revert:${id}`);
    try {
      const res = await api.revertTweak(id);
      setDiag(res.diagnosis);
      setAppliedTweaks(res.applied);
      notify(res.message);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setTweakBusy(null);
    }
  };

  const revertAllTweaks = async () => {
    setTweakBusy("revert-all");
    try {
      const res = await api.revertAllTweaks();
      setDiag(res.diagnosis);
      setAppliedTweaks(res.applied);
      notify(res.message);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setTweakBusy(null);
    }
  };

  const refreshSessions = () => api.listSessions().then(setSessions);
  const refreshOptimizedGames = useCallback(
    () => api.listOptimizedProfiles().then(setOptimizedProfiles).catch(() => {}),
    [],
  );
  const installedCount = useMemo(
    () => games.filter((g) => isGameInstalled(g)).length,
    [games],
  );
  const optimizedCount = useMemo(
    () => games.filter((g) => isGameInstalled(g) && !!optimizedProfiles[g.id]).length,
    [games, optimizedProfiles],
  );

  useEffect(() => {
    api.getConfig().then((c) => {
      const anim = c.animations ?? true;
      setCfg({
        ...c,
        animations: anim,
        theme: normalizeTheme(c.theme),
        overlay: { ...DEFAULT_OVERLAY, ...c.overlay },
        metadata_sources: { ...DEFAULT_METADATA_SOURCES, ...c.metadata_sources },
        library_integrations: { ...DEFAULT_LIBRARY_INTEGRATIONS, ...c.library_integrations },
      });
      if (!anim) setSplash("gone");
    });
    const tOut = setTimeout(() => setSplash((s) => (s === "in" ? "out" : s)), 1900);
    const tGone = setTimeout(() => setSplash("gone"), 2380);
    api.getDiagnosis().then((d) => d && setDiag(d));
    api.listAppliedTweaks().then(setAppliedTweaks);
    refreshOptimizedGames();
    runDiag();
    api.listGames().then(setGames);
    refreshSessions();
    api.captureStatus().then(setCap);
    api.getUpdateStatus().then(setUpd).catch(() => {});
    const un = [
      listen<CaptureStatus>("capture-status", (e) => setCap(e.payload)),
      listen<Game[]>("games-updated", (e) => {
        setGames(e.payload);
        refreshOptimizedGames();
      }),
      listen<UpdateStatus>("updater-status", (e) => {
        setInstallingUpd(e.payload.state === "installing");
        setUpd((prev) => {
          if (e.payload.state === "ready" && prev?.state !== "ready") {
            setUpdDismissed(false);
          }
          return e.payload;
        });
      }),
      listen<Config>("config-updated", (e) => {
        const c = e.payload;
        setCfg({
          ...c,
          animations: c.animations ?? true,
          theme: normalizeTheme(c.theme),
          overlay: { ...DEFAULT_OVERLAY, ...c.overlay },
          metadata_sources: { ...DEFAULT_METADATA_SOURCES, ...c.metadata_sources },
          library_integrations: { ...DEFAULT_LIBRARY_INTEGRATIONS, ...c.library_integrations },
        });
      }),
      listen<Session>("session-saved", (e) => {
        refreshSessions();
        notify(formatSavedSession(e.payload));
      }),
      listen<string>("session-error", (e) => notify(e.payload, true)),
    ];
    const t = setInterval(() => !document.hidden && api.captureStatus().then(setCap), 2000);
    return () => {
      clearTimeout(tOut);
      clearTimeout(tGone);
      un.forEach((p) => p.then((f) => f()));
      clearInterval(t);
    };
  }, []);

  const checkUpdates = async (force = true) => {
    try {
      const st = await api.checkForUpdates(force);
      setUpd(st);
      if (st.state === "up_to_date") {
        notify(`VONRYX ${formatVersionBuild(st.current_version)} já está na versão mais recente`);
      } else if (st.state === "ready" && st.version) {
        setUpdDismissed(false);
        notify(`Atualização ${formatUpdateLabel(st.current_version, st.version)} pronta para instalar`);
      } else if (st.state === "error" && st.error) {
        notify(st.error, true);
      }
    } catch (e) {
      notify(String(e), true);
    }
  };

  const installUpdate = async () => {
    if (installingUpd || upd?.state === "installing") return;
    setInstallingUpd(true);
    try {
      await api.installPendingUpdate();
    } catch (e) {
      setInstallingUpd(false);
      notify(String(e), true);
      api.getUpdateStatus().then(setUpd).catch(() => {});
      api.captureStatus().then(setCap).catch(() => {});
    }
  };

  const toggleUpdateOnGameExit = async (enabled: boolean) => {
    try {
      const st = await api.setUpdateOnGameExit(enabled);
      setUpd(st);
      if (st.state === "installing") {
        setInstallingUpd(true);
        notify("Aplicando atualização e reiniciando…");
      } else if (enabled) {
        notify(`Atualização agendada para quando ${cap?.game_name || "o jogo"} fechar`);
      } else {
        notify("Agendamento ao fechar o jogo cancelado");
      }
    } catch (e) {
      notify(String(e), true);
    }
  };

  const stopActiveCapture = async () => {
    if (stoppingCap) return;
    setStoppingCap(true);
    try {
      const s = await api.stopCapture();
      setCap(await api.captureStatus());
      if (s) notify(formatSavedSession(s));
      else notify("Captura encerrada");
      refreshSessions();
    } catch (e) {
      notify(String(e), true);
      setCap(await api.captureStatus());
    } finally {
      setStoppingCap(false);
    }
  };

  const report = async () => {
    try {
      await api.generateReport(true);
      notify("Página personalizada gerada e aberta no navegador");
    } catch (e) {
      notify(String(e), true);
    }
  };

  return (
    <ThemeContext.Provider value={activeTheme}>
      <div className="window" data-motion={animations ? "on" : "off"} data-theme={activeTheme}>
      <Titlebar
        cap={cap}
        busy={diagBusy}
        upd={upd}
        onUpdateClick={() => {
          if (upd?.state === "ready" && updDismissed) {
            setUpdDismissed(false);
            mainRef.current?.scrollTo({ top: 0, behavior: animations ? "smooth" : "auto" });
            return;
          }
          if (upd?.state === "ready") setUpdDismissed(false);
          navigate("config", null);
        }}
      />
      {splash !== "gone" && animations && (
        <SplashScreen fading={splash === "out"} onSkip={() => setSplash("gone")} />
      )}
      <div className="shell">
        <aside>
          <div className="nav-label">Menu</div>
          <nav ref={navRef}>
            {NAV.map((n) => (
              <button
                key={n.id}
                className={page === n.id ? "on" : ""}
                onClick={() => navigate(n.id, null)}
              >
                <span className="nav-ic">{Icons[n.id]}</span>
                <span>{n.label}</span>
                {n.id === "jogos" && installedCount > 0 && <em className="nav-cnt">{installedCount}</em>}
                {n.id === "sessoes" && sessions.length > 0 && <em className="nav-cnt">{sessions.length}</em>}
              </button>
            ))}
          </nav>
          <div className="aside-foot">
            <CaptureBadge cap={cap} stopping={stoppingCap} onStop={stopActiveCapture} />
            <button className="btn primary full" onClick={report}>
              {Ui.external}
              Gerar minha página
            </button>
          </div>
        </aside>
        <main ref={mainRef}>
          {(upd?.state === "installing" || installingUpd) && (
            <div className={`upd-banner installing${isLibraryView ? " is-library" : ""}`}>
              <div className="upd-banner-info">
                <span className="upd-ic">
                  <span className="spin" style={{ display: "inline-flex" }}>{Ui.refresh}</span>
                </span>
                <div>
                  <b>
                    {cap?.active
                      ? `Parando monitoramento e aplicando ${formatUpdateLabel(upd?.current_version, upd?.version)}…`
                      : `Aplicando atualização ${formatUpdateLabel(upd?.current_version, upd?.version)}…`}
                  </b>
                  <small>Sua sessão é salva com segurança e o VONRYX reinicia em instantes</small>
                </div>
              </div>
            </div>
          )}
          {upd?.state === "ready" && !installingUpd && !updDismissed && (
            <div className={`upd-banner${isLibraryView ? " is-library" : ""}`}>
              <div className="upd-banner-info">
                <span className="upd-ic">{Ui.download}</span>
                <div>
                  <b>
                    {cap?.active && upd.install_on_game_exit
                      ? `Atualização ${formatUpdateLabel(upd.current_version, upd.version)} agendada para o fim de ${cap.game_name}`
                      : `Atualização ${formatUpdateLabel(upd.current_version, upd.version)} pronta para instalar`}
                  </b>
                  <small>
                    {cap?.active && upd.install_on_game_exit
                      ? "Será aplicada automaticamente ao fechar o jogo · ou pare o monitoramento agora"
                      : cap?.active
                        ? `Monitorando ${cap.game_name} agora · sua sessão será salva antes de reiniciar`
                        : extractReleaseHighlights(upd.notes, 1)[0] ||
                          "Baixada e verificada em segundo plano · reinicia em poucos segundos"}
                  </small>
                </div>
              </div>
              <div className="upd-actions">
                {cap?.active && (
                  <button
                    className="btn ghost sm"
                    onClick={() => toggleUpdateOnGameExit(!upd.install_on_game_exit)}
                  >
                    {upd.install_on_game_exit ? "Cancelar agendamento" : "Ao fechar o jogo"}
                  </button>
                )}
                <button className="btn ghost sm" onClick={() => setUpdDismissed(true)}>
                  Depois
                </button>
                <button className="btn primary sm" onClick={installUpdate}>
                  {cap?.active ? "Parar monitoramento e reiniciar" : "Aceitar e reiniciar"}
                </button>
              </div>
            </div>
          )}
          <div
            key={page === "jogos" && selectedGameId ? `game:${selectedGameId}` : page}
            className={`content page-stage${isLibraryView ? " is-library" : ""}`}
          >
            {page === "painel" && (
              <Painel
                diag={diag}
                busy={diagBusy}
                appliedTweaks={appliedTweaks}
                tweakBusy={tweakBusy}
                onApplyTweak={applyTweak}
                onRevertTweak={revertTweak}
                games={games}
                optimizedCount={optimizedCount}
                sessions={sessions}
                cap={cap}
                go={(p) => navigate(p, null)}
              />
            )}
            {page === "diagnostico" && (
              <Diagnostico
                diag={diag}
                busy={diagBusy}
                run={runDiag}
                appliedTweaks={appliedTweaks}
                tweakBusy={tweakBusy}
                onApply={applyTweak}
                onApplyAll={applyAllTweaks}
                onRevert={revertTweak}
                onRevertAll={revertAllTweaks}
              />
            )}
            {page === "jogos" && !selectedGameId && (
              <Jogos
                games={games}
                setGames={setGames}
                sessions={sessions}
                optimizedProfiles={optimizedProfiles}
                refreshOptimizedGames={refreshOptimizedGames}
                favIds={favIds}
                hiddenIds={hiddenIds}
                onToggleFav={toggleFav}
                cap={cap}
                animations={animations}
                notify={notify}
                onStop={refreshSessions}
                onOpen={(id) => navigate("jogos", id)}
              />
            )}
            {page === "jogos" && selectedGameId && (
              <GameDetail
                game={games.find((g) => g.id === selectedGameId) ?? null}
                appliedProfile={optimizedProfiles[selectedGameId]}
                isFav={favIds.has(selectedGameId)}
                isHidden={hiddenIds.has(selectedGameId)}
                onToggleFav={() => toggleFav(selectedGameId)}
                onToggleHidden={() => toggleHidden(selectedGameId)}
                setGames={setGames}
                sessions={sessions.filter((s) => s.game_id === selectedGameId)}
                diag={diag}
                theme={activeTheme}
                cap={cap}
                setCap={setCap}
                notify={notify}
                refreshSessions={refreshSessions}
                refreshOptimizedGames={refreshOptimizedGames}
                onBack={() => window.history.back()}
              />
            )}
            {page === "sessoes" && <Sessoes sessions={sessions} refresh={refreshSessions} />}
            {page === "config" && (
              <Ajustes
                cfg={cfg}
                setCfg={setCfg}
                save={saveConfig}
                games={games}
                setGames={setGames}
                notify={notify}
                upd={upd}
                cap={cap}
                installingUpd={installingUpd}
                onCheckUpdates={() => checkUpdates(true)}
                onInstallUpdate={installUpdate}
                onToggleUpdateOnGameExit={toggleUpdateOnGameExit}
              />
            )}
          </div>
        </main>
      </div>
      {toast && <div className={`toast ${toast.err ? "err" : ""}`}>{toast.msg}</div>}
      </div>
    </ThemeContext.Provider>
  );
}

function Titlebar({
  cap,
  busy,
  upd,
  onUpdateClick,
}: {
  cap: CaptureStatus | null;
  busy: boolean;
  upd: UpdateStatus | null;
  onUpdateClick: () => void;
}) {
  const win = useMemo(() => getCurrentWindow(), []);
  const [maxed, setMaxed] = useState(false);

  useEffect(() => {
    const sync = () => win.isMaximized().then(setMaxed).catch(() => {});
    sync();
    window.addEventListener("resize", sync);
    return () => window.removeEventListener("resize", sync);
  }, [win]);

  const toggleMax = () => win.toggleMaximize().then(() => win.isMaximized().then(setMaxed));
  const markMode = cap?.active || busy ? "pulse" : "static";

  return (
    <header className="titlebar" data-tauri-drag-region onDoubleClick={toggleMax}>
      <div className="tb-brand" data-tauri-drag-region>
        <MonolithMark size={20} mode={markMode} className="tb-mark" />
        <span className="tb-name" data-tauri-drag-region>VON<b>RYX</b></span>
        <span className="tb-ver" data-tauri-drag-region title="Atualizações automáticas em segundo plano ativas">{formatVersionBuild(upd?.current_version ?? "0.3.2")}</span>
      </div>

      <div className="tb-drag" data-tauri-drag-region />

      {upd?.state === "downloading" && (
        <button className="tb-pill upd" onClick={onUpdateClick} title="Recebendo atualização em segundo plano">
          <i />
          <span>Baixando · {upd.pct}%</span>
        </button>
      )}
      {upd?.state === "installing" && (
        <button className="tb-pill upd ready" onClick={onUpdateClick} title="Aplicando atualização e reiniciando">
          <i />
          <span>Atualizando…</span>
        </button>
      )}
      {upd?.state === "ready" && (
        <button
          className="tb-pill upd ready"
          onClick={onUpdateClick}
          title={
            upd.install_on_game_exit && cap?.active
              ? `Atualização ${formatUpdateLabel(upd.current_version, upd.version)} agendada para ao fechar ${cap.game_name}`
              : `Atualização ${formatUpdateLabel(upd.current_version, upd.version)} pronta para aceitar e reiniciar`
          }
        >
          <i />
          <span>{upd.install_on_game_exit && cap?.active ? "Atualiza ao sair" : "Atualização pronta"}</span>
        </button>
      )}

      {cap && (
        <div
          className={`tb-pill ${cap.active ? "live" : cap.elevated ? "ok" : "warn"}`}
          title={cap.last_error || undefined}
          data-tauri-drag-region
        >
          <i />
          <span>
            {cap.active
              ? `Gravando ${cap.game_name} · ${Math.floor(cap.elapsed_s / 60)}:${String(cap.elapsed_s % 60).padStart(2, "0")}${cap.fallback_active ? " · anti-cheat" : ""}`
              : cap.elevated
                ? "Monitor ativo"
                : "Modo manual"}
          </span>
        </div>
      )}

      <div className="tb-controls">
        <button className="tb-btn" title="Minimizar" onClick={() => win.minimize()}>
          <svg viewBox="0 0 12 12"><path d="M2 6h8" stroke="currentColor" strokeWidth="1.2" /></svg>
        </button>
        <button className="tb-btn" title={maxed ? "Restaurar" : "Maximizar"} onClick={toggleMax}>
          {maxed ? (
            <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.15">
              <rect x="2" y="3.8" width="6.2" height="6.2" rx="0.6" />
              <path d="M3.8 3.8V2.5a.5.5 0 01.5-.5H9.5a.5.5 0 01.5.5v5.2a.5.5 0 01-.5.5H8.2" />
            </svg>
          ) : (
            <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.15">
              <rect x="2.2" y="2.2" width="7.6" height="7.6" rx="0.8" />
            </svg>
          )}
        </button>
        <button className="tb-btn close" title="Esconder na bandeja" onClick={() => win.close()}>
          <svg viewBox="0 0 12 12" stroke="currentColor" strokeWidth="1.25" strokeLinecap="round">
            <path d="M2.5 2.5l7 7M9.5 2.5l-7 7" />
          </svg>
        </button>
      </div>
    </header>
  );
}

function CaptureBadge({
  cap,
  stopping,
  onStop,
}: {
  cap: CaptureStatus | null;
  stopping?: boolean;
  onStop?: () => void;
}) {
  if (!cap) return null;
  if (cap.active)
    return (
      <div className="badge live" title={cap.last_error || undefined}>
        <div className="badge-row">
          <i />
          <span>{cap.game_name}</span>
        </div>
        <div className="badge-foot">
          <small>
            {Math.floor(cap.elapsed_s / 60)}:{String(cap.elapsed_s % 60).padStart(2, "0")}
          </small>
          {onStop && (
            <button
              type="button"
              className="badge-stop"
              disabled={stopping}
              onClick={onStop}
              title="Parar captura"
            >
              <svg width="9" height="9" viewBox="0 0 10 10" fill="currentColor" aria-hidden="true">
                <rect x="1.5" y="1.5" width="7" height="7" rx="1.4" />
              </svg>
              {stopping ? "Parando…" : "Parar"}
            </button>
          )}
        </div>
      </div>
    );
  return (
    <div className="badge">
      <div className="badge-row">
        <i className={cap.elevated ? "ok" : "warn"} />
        <span>{cap.elevated ? "Monitorando jogos" : "Monitor manual"}</span>
      </div>
      <small>
        {cap.elevated
          ? "Captura automática ao abrir jogos"
          : "Execute como admin para auto-captura"}
      </small>
    </div>
  );
}

function ScoreRing({ score, size = 148 }: { score: number; size?: number }) {
  const r = size / 2 - 12, C = 2 * Math.PI * r;
  const [shown, setShown] = useState(0);
  const col = scoreColor(score);
  useEffect(() => {
    const id = requestAnimationFrame(() => setShown(score));
    return () => cancelAnimationFrame(id);
  }, [score]);
  return (
    <div className="ring" style={{ width: size, height: size }}>
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`}>
        <circle cx={size / 2} cy={size / 2} r={r} stroke="var(--ring-track)" strokeWidth="8" fill="none" />
        <circle
          cx={size / 2} cy={size / 2} r={r}
          stroke={col} strokeWidth="8" fill="none" strokeLinecap="round"
          strokeDasharray={C} strokeDashoffset={C * (1 - shown / 100)}
          className="arc"
        />
      </svg>
      <div className="val">
        <b>{score}</b>
        <span>Nota do PC</span>
      </div>
    </div>
  );
}

function Painel({
  diag, busy, appliedTweaks, tweakBusy, onApplyTweak, onRevertTweak, games, optimizedCount, sessions, cap, go,
}: {
  diag: Diagnosis | null; busy: boolean; appliedTweaks: TweakBackup[]; tweakBusy: string | null;
  onApplyTweak: (id: string) => void; onRevertTweak: (id: string) => void;
  games: Game[]; optimizedCount: number; sessions: Session[]; cap: CaptureStatus | null; go: (p: Page) => void;
}) {
  const problems = diag?.checks.filter((c) => c.status === "problema") ?? [];
  const backupMap = useMemo(() => new Map(appliedTweaks.map((b) => [b.id, b])), [appliedTweaks]);
  const hw = diag?.hardware, gpu = hw?.gpus[0];
  const installedGames = useMemo(() => games.filter((g) => isGameInstalled(g)).length, [games]);
  const uninstalledGames = games.length - installedGames;
  return (
    <>
      <div className="page-head">
        <div>
          <div className="kicker">Painel</div>
          <h1>{busy && !diag ? "Analisando seu PC…" : problems.length ? `${problems.length} ${problems.length > 1 ? "pontos" : "ponto"} para melhorar` : "Seu PC está em dia"}</h1>
          <p className="page-sub">
            {hw ? `${hw.motherboard} · ${hw.os}` : "Coletando hardware e verificações do sistema…"}
          </p>
        </div>
        <button className="btn ghost" onClick={() => go("diagnostico")}>
          Ver diagnóstico
          {Ui.arrowRight}
        </button>
      </div>

      <div className="hero-grid">
        <div className="card score-card stagger" style={stagger(0)}>
          {diag && !busy ? (
            <>
              <ScoreRing score={diag.score} />
              <span className="score-pill">
                <i style={{ background: scoreColor(diag.score) }} />
                {scoreTag(diag.score)}
              </span>
            </>
          ) : (
            <MonolithLoader size={120} label="Analisando seu PC…" />
          )}
        </div>

        <div className="grid g2 hw-grid">
          <Kpi
            idx={1}
            k="Processador"
            v={hw?.cpu.name}
            sub={hw ? `${hw.cpu.cores} núcleos · ${hw.cpu.threads} threads` : undefined}
          />
          <Kpi
            idx={2}
            k="Placa de vídeo"
            v={gpu?.name}
            sub={gpu ? `${gpu.vram_mb ? `${fmt(gpu.vram_mb / 1024)} GB VRAM` : gpu.vendor} · driver ${gpu.driver_date}` : undefined}
          />
          <Kpi
            idx={3}
            k="Memória"
            v={hw ? `${fmt(hw.ram.total_gb)} GB ${hw.ram.kind}` : undefined}
            sub={hw ? `${hw.ram.configured_mts} MT/s · ${hw.ram.sticks.length} pente(s)` : undefined}
          />
          <Kpi
            idx={4}
            k="Monitor"
            v={gpu ? `${gpu.refresh_hz} Hz` : undefined}
            sub={gpu ? `${gpu.resolution}${gpu.max_refresh_hz > gpu.refresh_hz ? ` (máx. ${gpu.max_refresh_hz} Hz)` : " · nativa"}` : undefined}
          />
        </div>
      </div>

      {problems.length > 0 && (
        <section className="sec">
          <div className="sec-head">
            <h3>Maiores ganhos agora</h3>
            <button className="btn link" onClick={() => go("diagnostico")}>
              Ver todos
              {Ui.arrowRight}
            </button>
          </div>
          <div className="grid">
            {problems.sort((a, b) => b.penalty - a.penalty).slice(0, 3).map((c, idx) => (
              <CheckCard
                key={c.id}
                c={c}
                idx={idx + 5}
                compact
                backup={backupMap.get(c.id)}
                tweakBusy={tweakBusy}
                onApply={onApplyTweak}
                onRevert={onRevertTweak}
              />
            ))}
          </div>
        </section>
      )}

      <section className="sec">
        <h3>Resumo</h3>
        <div className="grid g3 summary-grid">
          <button className="card stat-card clickable stagger" style={stagger(5)} onClick={() => go("jogos")}>
            <small>Jogos instalados</small>
            <b>{installedGames}</b>
            <span className={optimizedCount > 0 ? "inline-stat c-grn" : undefined}>
              {optimizedCount > 0 ? (
                <>
                  {Ui.zapXs}
                  {optimizedCount} {optimizedCount === 1 ? "otimizado" : "otimizados"}
                  {uninstalledGames > 0 ? ` · ${uninstalledGames} na conta` : ""}
                </>
              ) : uninstalledGames > 0 ? (
                `${uninstalledGames} jogos não instalados na conta`
              ) : (
                "Steam, Epic, GOG, Ubisoft, EA e Xbox"
              )}
            </span>
          </button>
          <button className="card stat-card clickable stagger" style={stagger(6)} onClick={() => go("sessoes")}>
            <small>Sessões medidas</small>
            <b>{sessions.length}</b>
            <span>{sessions.length ? "Última medição salva" : "Abra um jogo para começar"}</span>
          </button>
          <div className="card stat-card stagger" style={stagger(7)}>
            <small>Monitoramento</small>
            <b className={cap?.active ? "c-red" : cap?.elevated ? "c-grn" : "c-cyan"}>
              {cap?.active ? "Gravando" : cap?.elevated ? "Ativo" : "Manual"}
            </b>
            <span>{cap?.active ? cap.game_name : cap?.elevated ? "Pronto em segundo plano" : "Execute como admin p/ auto-medir"}</span>
          </div>
        </div>
      </section>
    </>
  );
}

function Kpi({ k, v, sub, idx = 0 }: { k: string; v?: string; sub?: string; idx?: number }) {
  return (
    <div className="card kpi stagger" style={stagger(idx)}>
      <small>{k}</small>
      <b title={v}>{v ?? <span className="skeleton line" />}</b>
      <span className="kpi-sub">{sub ?? "\u00A0"}</span>
    </div>
  );
}

const FRIENDLY_CHECK_TITLES: Record<string, string> = {
  power_plan: "Desempenho de Energia",
  game_mode: "Prioridade para Jogos",
  hags: "Aceleração Gráfica",
  game_dvr: "Recursos em Segundo Plano",
  refresh: "Taxa de Atualização da Tela",
  hvci: "Proteção de Memória",
  rebar: "Acesso Rápido à Memória de Vídeo",
};

function friendlyCheckTitle(id: string, fallback: string): string {
  return FRIENDLY_CHECK_TITLES[id] ?? fallback;
}

function friendlyCheckDetail(c: Check): string {
  switch (c.id) {
    case "power_plan":
      return c.status === "problema"
        ? "Modo econômico ativo — limitando o desempenho em jogos"
        : "Energia configurada para desempenho em jogos";
    case "game_mode":
      return c.status === "problema"
        ? "Prioridade dedicada para jogos desativada"
        : "Prioridade dedicada para jogos ativa";
    case "hags":
      return c.status === "problema"
        ? "Aceleração gráfica desativada — pode melhorar a fluidez"
        : "Aceleração gráfica em dia";
    case "game_dvr":
      return c.status === "problema"
        ? "Processos em segundo plano consumindo FPS"
        : "Sem sobrecarga em segundo plano";
    case "hvci":
      return c.status === "ok"
        ? "Configuração favorável para jogos"
        : "Proteção extra ativa (foco em segurança do sistema)";
    case "rebar":
      return c.status === "ok"
        ? "Ativado — placa de vídeo com acesso ampliado à memória"
        : c.status === "problema"
          ? "Desativado — pode liberar mais FPS em jogos compatíveis"
          : "Verifique a opção na BIOS da placa-mãe";
    default:
      return c.detail;
  }
}

function CheckCard({
  c, compact, idx = 0, backup, tweakBusy, onApply, onRevert,
}: {
  c: Check; compact?: boolean; idx?: number;
  backup?: TweakBackup; tweakBusy?: string | null;
  onApply?: (id: string) => void; onRevert?: (id: string) => void;
}) {
  const showManualSteps = !c.fixable && c.how_to.length > 0;
  const [open, setOpen] = useState(!compact && c.status === "problema" && showManualSteps);
  const icon = { problema: Ui.alert, ok: Ui.check, info: Ui.info }[c.status];
  const canApply = c.status === "problema" && !!c.fixable && !!onApply;
  const canRevert = !!backup && !!onRevert;
  const busyHere = tweakBusy === c.id || tweakBusy === `revert:${c.id}` || tweakBusy === "all" || tweakBusy === "revert-all";
  const title = friendlyCheckTitle(c.id, c.title);
  const detail = friendlyCheckDetail(c);

  return (
    <div
      className={`card chk st-${c.status} stagger ${showManualSteps ? "expandable" : ""}`}
      style={stagger(idx)}
      onClick={() => showManualSteps && setOpen(!open)}
    >
      <div className="dot">{icon}</div>
      <div className="grow">
        <div className="chk-top">
          <b>{title}</b>
          <span className="tag">{c.category}</span>
          {c.status === "problema" && <span className="tag hot">Impacto {c.impact}</span>}
          {canApply && <span className="tag auto">{c.requires_reboot ? "1 clique · reinício" : "1 clique"}</span>}
          {backup && <span className="tag applied">{Ui.checkXs} Otimizado pelo VONRYX</span>}
        </div>
        <div className="mut sm">{detail}</div>
        {open && showManualSteps && <ol className="steps-in">{c.how_to.map((h, i) => <li key={i}>{h}</li>)}</ol>}
      </div>
      {(canApply || canRevert) && (
        <div className="chk-actions" onClick={(e) => e.stopPropagation()}>
          {canApply && (
            <button
              className="btn primary sm"
              disabled={!!tweakBusy}
              onClick={() => onApply(c.id)}
              title={c.requires_reboot ? "Otimização segura e reversível (requer reiniciar o PC)" : "Otimização segura e reversível"}
            >
              {tweakBusy === c.id ? "Otimizando…" : "Otimizar"}
            </button>
          )}
          {canRevert && (
            <button
              className="btn ghost sm"
              disabled={!!tweakBusy}
              onClick={() => onRevert(c.id)}
              title="Restaurar configuração original do Windows"
            >
              {busyHere && tweakBusy === `revert:${c.id}` ? "Restaurando…" : "Restaurar"}
            </button>
          )}
        </div>
      )}
      {showManualSteps && <span className={`chev ${open ? "open" : ""}`}>{Ui.chevronDown}</span>}
    </div>
  );
}

function Diagnostico({
  diag, busy, run, appliedTweaks, tweakBusy, onApply, onApplyAll, onRevert, onRevertAll,
}: {
  diag: Diagnosis | null; busy: boolean; run: () => void;
  appliedTweaks: TweakBackup[]; tweakBusy: string | null;
  onApply: (id: string) => void; onApplyAll: () => void;
  onRevert: (id: string) => void; onRevertAll: () => void;
}) {
  const order = { problema: 0, info: 1, ok: 2 };
  const checks = useMemo(() => [...(diag?.checks ?? [])].sort((a, b) => order[a.status] - order[b.status] || b.penalty - a.penalty), [diag]);
  const backupMap = useMemo(() => new Map(appliedTweaks.map((b) => [b.id, b])), [appliedTweaks]);
  const hw = diag?.hardware;
  const okCount = checks.filter((c) => c.status === "ok").length;
  const probCount = checks.filter((c) => c.status === "problema").length;
  const fixableProblems = checks.filter((c) => c.status === "problema" && c.fixable);
  const hasRebootPending = appliedTweaks.some((b) => b.requires_reboot);

  return (
    <>
      <div className="page-head">
        <div>
          <div className="kicker">Diagnóstico</div>
          <h1>Raio-X do PC</h1>
          {diag && (
            <p className="page-sub">
              Nota {diag.score}/100 · {okCount} itens em dia{probCount ? ` · ${probCount} para ajustar` : ""} · {new Date(diag.generated_at).toLocaleString("pt-BR")}
            </p>
          )}
        </div>
        <div className="row" style={{ gap: 8 }}>
          {fixableProblems.length > 0 && (
            <button className="btn primary" onClick={onApplyAll} disabled={busy || !!tweakBusy}>
              {tweakBusy === "all" ? "Otimizando…" : `Otimizar Windows (${fixableProblems.length})`}
            </button>
          )}
          <button className="btn" onClick={run} disabled={busy || !!tweakBusy}>{busy ? "Analisando…" : "Analisar novamente"}</button>
        </div>
      </div>

      {diag && appliedTweaks.length > 0 && (
        <div className="card tweak-backup-box stagger" style={stagger(0)}>
          <div className="row between" style={{ gap: 12, marginBottom: 8 }}>
            <div>
              <div className="kicker">Otimizações ativas</div>
              <b style={{ fontSize: 14, fontWeight: 500 }}>
                {appliedTweaks.length} {appliedTweaks.length === 1 ? "otimização ativa" : "otimizações ativas"} pelo VONRYX
              </b>
              {hasRebootPending && (
                <span className="tag hot" style={{ marginLeft: 8 }}>Reinício pendente</span>
              )}
            </div>
            <button className="btn ghost sm" onClick={onRevertAll} disabled={!!tweakBusy}>
              {tweakBusy === "revert-all" ? "Restaurando…" : "Restaurar tudo"}
            </button>
          </div>
          <div className="tweak-backup-list">
            {appliedTweaks.map((b) => (
              <div key={b.id} className="tweak-backup-row">
                <div className="grow">
                  <b>{friendlyCheckTitle(b.id, b.title)}</b>
                  <span className="mut sm"> · <em className="c-cyan">Otimizado</em></span>
                </div>
                <button className="btn ghost sm" onClick={() => onRevert(b.id)} disabled={!!tweakBusy}>
                  {tweakBusy === `revert:${b.id}` ? "Restaurando…" : "Restaurar"}
                </button>
              </div>
            ))}
          </div>
        </div>
      )}

      {diag && appliedTweaks.length === 0 && (
        <div className="card tweak-strip stagger" style={stagger(0)}>
          <span className="tweak-strip-ic">{Ui.zap}</span>
          <div className="grow sm">
            {fixableProblems.length > 0 ? (
              <>
                <b>Otimizador do Windows pronto:</b> {fixableProblems.length} {fixableProblems.length === 1 ? "melhoria disponível" : "melhorias disponíveis"} em 1 clique, reversível quando quiser
              </>
            ) : (
              <>
                <b>Sistema calibrado:</b> nenhuma otimização pendente para jogos
              </>
            )}
          </div>
        </div>
      )}

      {busy && !diag ? (
        <div className="card diag-loading stagger" style={stagger(0)}>
          <MonolithLoader size={126} label="Executando Raio-X do PC…" />
        </div>
      ) : (
        <div className="grid">
          {checks.map((c, idx) => (
            <CheckCard
              key={c.id}
              c={c}
              idx={idx + 1}
              backup={backupMap.get(c.id)}
              tweakBusy={tweakBusy}
              onApply={onApply}
              onRevert={onRevert}
            />
          ))}
        </div>
      )}

      {hw && (
        <section className="sec stagger" style={stagger(8)}>
          <h3>Hardware detectado</h3>
          <table className="tbl">
            <tbody>
              <tr><td>Processador</td><td>{hw.cpu.name} · {hw.cpu.cores}C/{hw.cpu.threads}T</td></tr>
              {hw.gpus.map((g, i) => (
                <tr key={i}>
                  <td>Placa de vídeo</td>
                  <td>
                    {g.name} · {fmt(g.vram_mb / 1024)} GB
                    {g.rebar_mb ? (g.rebar_mb >= 1024 ? ` · ReBAR ${fmt(g.rebar_mb / 1024)} GB` : ` · ReBAR off (${g.rebar_mb} MB)`) : ""}
                    {" · "}driver {g.driver_version} ({g.driver_date})
                  </td>
                </tr>
              ))}
              <tr><td>Memória</td><td>{hw.ram.total_gb} GB {hw.ram.kind} · {hw.ram.configured_mts} MT/s · {hw.ram.sticks.map((s) => `${s.slot}: ${s.capacity_gb} GB ${s.part_number}`).join(" | ")}</td></tr>
              <tr><td>Placa-mãe</td><td>{hw.motherboard} · BIOS {hw.bios}</td></tr>
              <tr><td>Sistema</td><td>{hw.os}</td></tr>
              {hw.disks.map((d, i) => <tr key={i}><td>Disco</td><td>{d.name} · {d.kind} · {fmt(d.size_gb)} GB</td></tr>)}
            </tbody>
          </table>
        </section>
      )}
    </>
  );
}

function gameMetaLine(g: Game): string {
  const parts: string[] = [];
  if (g.genres && g.genres.length > 0) parts.push(g.genres.slice(0, 2).join(" · "));
  if (g.developer) parts.push(g.developer);
  return parts.join(" · ");
}

type LibStatusTab = "installed" | "all" | "uninstalled" | "optimized" | "favorites";
type LibSort = "name_asc" | "name_desc" | "last_session" | "fps_desc" | "playtime_desc" | "year_desc" | "year_asc" | "launcher";
type LibGroup = "none" | "launcher" | "install" | "genre" | "letter" | "optimized";
type CardSize = "sm" | "md" | "lg";

type FilterPreset = {
  id: string;
  name: string;
  tab: LibStatusTab;
  launchers: string[];
  genres: string[];
  onlyMeasured: boolean;
  onlyOptimized: boolean;
  onlyWithCover: boolean;
  sort: LibSort;
  group: LibGroup;
};

function loadFilterPresets(): FilterPreset[] {
  try {
    const raw = localStorage.getItem("vonryx-filter-presets");
    if (!raw) return [];
    const arr = JSON.parse(raw);
    return Array.isArray(arr) ? arr : [];
  } catch {
    return [];
  }
}

function saveFilterPresets(list: FilterPreset[]) {
  try {
    localStorage.setItem("vonryx-filter-presets", JSON.stringify(list));
  } catch {
    // ignore
  }
}

function fmtPlaytime(mins?: number): string | null {
  if (!mins || mins <= 0) return null;
  if (mins < 60) return `${mins} min`;
  const h = mins / 60;
  return h >= 10 ? `${Math.round(h)} h` : `${h.toFixed(1).replace(".", ",")} h`;
}

function buildPageTokens(cur: number, total: number): (number | "dots")[] {
  if (total <= 7) return Array.from({ length: total }, (_, i) => i + 1);
  if (cur <= 4) return [1, 2, 3, 4, 5, "dots", total];
  if (cur >= total - 3) return [1, "dots", total - 4, total - 3, total - 2, total - 1, total];
  return [1, "dots", cur - 1, cur, cur + 1, "dots", total];
}

function Jogos({ games, setGames, sessions, optimizedProfiles, refreshOptimizedGames, favIds, hiddenIds, onToggleFav, cap, animations, notify, onStop, onOpen }: {
  games: Game[]; setGames: (g: Game[]) => void; sessions: Session[]; optimizedProfiles: Record<string, OptimizedGameProfile>;
  refreshOptimizedGames: () => void; favIds: Set<string>; hiddenIds: Set<string>; onToggleFav: (id: string) => void;
  cap: CaptureStatus | null; animations: boolean; notify: (m: string, e?: boolean) => void; onStop: () => void; onOpen: (id: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [q, setQ] = useState(() => sessionStorage.getItem("vonryx-lib-q") ?? "");
  const [tab, setTab] = useState<LibStatusTab>(() => {
    const saved = sessionStorage.getItem("vonryx-lib-tab") as LibStatusTab | null;
    return saved && ["installed", "all", "uninstalled", "optimized", "favorites"].includes(saved) ? saved : "installed";
  });
  const [sort, setSort] = useState<LibSort>(() => (localStorage.getItem("vonryx-lib-sort") as LibSort) || "name_asc");
  const [group, setGroup] = useState<LibGroup>(() => (localStorage.getItem("vonryx-lib-group") as LibGroup) || "none");
  const [showFilters, setShowFilters] = useState(false);
  const [selLaunchers, setSelLaunchers] = useState<string[]>(() => {
    try { return JSON.parse(sessionStorage.getItem("vonryx-lib-launchers") || "[]"); } catch { return []; }
  });
  const [selGenres, setSelGenres] = useState<string[]>(() => {
    try { return JSON.parse(sessionStorage.getItem("vonryx-lib-genres") || "[]"); } catch { return []; }
  });
  const [onlyMeasured, setOnlyMeasured] = useState(false);
  const [onlyOptimized, setOnlyOptimized] = useState(false);
  const [onlyWithCover, setOnlyWithCover] = useState(false);
  const [showHidden, setShowHidden] = useState(false);
  const [presets, setPresets] = useState<FilterPreset[]>(() => loadFilterPresets());
  const [presetDraft, setPresetDraft] = useState("");
  const [page, setPage] = useState<number>(() => {
    const saved = Number(sessionStorage.getItem("vonryx-lib-page") || "1");
    return Number.isFinite(saved) && saved >= 1 ? Math.floor(saved) : 1;
  });
  const [pageDir, setPageDir] = useState<"next" | "prev">("next");
  const [pageAnimKey, setPageAnimKey] = useState(0);
  const [view, setView] = useState<"grid" | "list">(() => (localStorage.getItem("vonryx-games-view") === "list" ? "list" : "grid"));
  const [cardSize, setCardSize] = useState<CardSize>(() => {
    const saved = localStorage.getItem("vonryx-card-size");
    return saved === "sm" || saved === "lg" ? saved : "md";
  });
  const [morphed, setMorphed] = useState(false);
  const [adding, setAdding] = useState(false);
  const [newName, setNewName] = useState("");
  const [newPath, setNewPath] = useState("");
  const [picking, setPicking] = useState(false);
  const [saveBusy, setSaveBusy] = useState(false);
  const filterSigRef = useRef<string | null>(null);

  useEffect(() => { sessionStorage.setItem("vonryx-lib-q", q); }, [q]);
  useEffect(() => { sessionStorage.setItem("vonryx-lib-tab", tab); }, [tab]);
  useEffect(() => { sessionStorage.setItem("vonryx-lib-launchers", JSON.stringify(selLaunchers)); }, [selLaunchers]);
  useEffect(() => { sessionStorage.setItem("vonryx-lib-genres", JSON.stringify(selGenres)); }, [selGenres]);
  useEffect(() => { sessionStorage.setItem("vonryx-lib-page", String(page)); }, [page]);
  useEffect(() => { localStorage.setItem("vonryx-lib-sort", sort); }, [sort]);
  useEffect(() => { localStorage.setItem("vonryx-lib-group", group); }, [group]);
  useEffect(() => { localStorage.setItem("vonryx-card-size", cardSize); }, [cardSize]);

  const byGame = useMemo(() => {
    const map: Record<string, Session[]> = {};
    for (const s of sessions) (map[s.game_id] ||= []).push(s);
    return map;
  }, [sessions]);

  const visibleBase = useMemo(
    () => (showHidden ? games : games.filter((g) => !hiddenIds.has(g.id))),
    [games, hiddenIds, showHidden],
  );

  const counts = useMemo(() => {
    let installed = 0, uninstalled = 0, optimized = 0, favorites = 0;
    for (const g of visibleBase) {
      if (isGameInstalled(g)) {
        installed++;
        if (optimizedProfiles[g.id]) optimized++;
      } else {
        uninstalled++;
      }
      if (favIds.has(g.id)) favorites++;
    }
    return { total: visibleBase.length, installed, uninstalled, optimized, favorites };
  }, [visibleBase, optimizedProfiles, favIds]);

  // Jogos no escopo da aba atual (para contadores precisos dos chips de loja/gênero)
  const tabScoped = useMemo(() => {
    return visibleBase.filter((g) => {
      const inst = isGameInstalled(g);
      if (tab === "installed" && !inst) return false;
      if (tab === "uninstalled" && inst) return false;
      if (tab === "optimized" && !(inst && optimizedProfiles[g.id])) return false;
      if (tab === "favorites" && !favIds.has(g.id)) return false;
      return true;
    });
  }, [visibleBase, tab, optimizedProfiles, favIds]);

  const launcherOptions = useMemo(() => {
    const m = new Map<string, number>();
    for (const g of tabScoped) m.set(g.launcher, (m.get(g.launcher) || 0) + 1);
    for (const l of selLaunchers) if (!m.has(l)) m.set(l, 0);
    return [...m.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  }, [tabScoped, selLaunchers]);

  const genreOptions = useMemo(() => {
    const m = new Map<string, number>();
    for (const g of tabScoped) {
      for (const gn of g.genres || []) m.set(gn, (m.get(gn) || 0) + 1);
    }
    for (const gn of selGenres) if (!m.has(gn)) m.set(gn, 0);
    return [...m.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).slice(0, 18);
  }, [tabScoped, selGenres]);

  const activeFilterCount =
    selLaunchers.length +
    selGenres.length +
    (onlyMeasured ? 1 : 0) +
    (onlyOptimized ? 1 : 0) +
    (onlyWithCover ? 1 : 0) +
    (showHidden ? 1 : 0);

  const sortGames = useCallback(
    (arr: Game[]) => {
      const lastFps = (g: Game) => {
        const m = byGame[g.id]?.[0]?.metrics;
        if (!m || isGpuOnly(m)) return -1;
        return gameplayStats(m).avg;
      };
      const lastTs = (g: Game) => byGame[g.id]?.[0]?.started_at || "";
      const sorted = [...arr];
      sorted.sort((a, b) => {
        switch (sort) {
          case "name_desc":
            return b.name.localeCompare(a.name, "pt-BR", { sensitivity: "base" });
          case "last_session":
            return lastTs(b).localeCompare(lastTs(a)) || a.name.localeCompare(b.name, "pt-BR", { sensitivity: "base" });
          case "fps_desc":
            return lastFps(b) - lastFps(a) || a.name.localeCompare(b.name, "pt-BR", { sensitivity: "base" });
          case "playtime_desc":
            return (b.playtime_mins || 0) - (a.playtime_mins || 0) || a.name.localeCompare(b.name, "pt-BR", { sensitivity: "base" });
          case "year_desc":
            return (b.release_year || "0000").localeCompare(a.release_year || "0000") || a.name.localeCompare(b.name, "pt-BR", { sensitivity: "base" });
          case "year_asc":
            return (a.release_year || "9999").localeCompare(b.release_year || "9999") || a.name.localeCompare(b.name, "pt-BR", { sensitivity: "base" });
          case "launcher":
            return a.launcher.localeCompare(b.launcher, "pt-BR") || a.name.localeCompare(b.name, "pt-BR", { sensitivity: "base" });
          default:
            return a.name.localeCompare(b.name, "pt-BR", { sensitivity: "base" });
        }
      });
      return sorted;
    },
    [sort, byGame],
  );

  const list = useMemo(() => {
    const term = normSearch(q.trim());
    const filtered = tabScoped.filter((g) => {
      if (term && !matchesGameQuery(g, term)) return false;
      if (selLaunchers.length > 0 && !selLaunchers.includes(g.launcher)) return false;
      if (selGenres.length > 0 && !(g.genres || []).some((gn) => selGenres.includes(gn))) return false;
      if (onlyMeasured && !(byGame[g.id]?.length > 0)) return false;
      if (onlyOptimized && !(isGameInstalled(g) && optimizedProfiles[g.id])) return false;
      if (onlyWithCover && !g.cover_url) return false;
      return true;
    });
    return sortGames(filtered);
  }, [tabScoped, q, selLaunchers, selGenres, onlyMeasured, onlyOptimized, onlyWithCover, sortGames, byGame, optimizedProfiles]);

  // Pesquisa global: encontra também jogos fora da aba ou filtros selecionados quando há termo na busca
  const outsideMatches = useMemo(() => {
    const term = normSearch(q.trim());
    if (!term) return [];
    const inIds = new Set(list.map((g) => g.id));
    const hits = games.filter((g) => !inIds.has(g.id) && matchesGameQuery(g, term));
    const sorted = sortGames(hits);
    sorted.sort((a, b) => Number(isGameInstalled(b)) - Number(isGameInstalled(a)));
    return sorted;
  }, [q, games, list, sortGames]);

  // Paginação fixa adaptada à densidade (mantém a tela enxuta sem rolagem infinita)
  const pageSize = view === "list" ? 24 : cardSize === "sm" ? 40 : cardSize === "lg" ? 18 : 28;
  const activePool = list.length > 0 ? list : outsideMatches;
  const totalPages = Math.max(1, Math.ceil(activePool.length / pageSize));
  const safePage = Math.min(page, totalPages);
  const pageStart = (safePage - 1) * pageSize;
  const pageEnd = Math.min(activePool.length, pageStart + pageSize);

  // Volta para a página 1 apenas quando os filtros mudam de fato (preserva a página ao voltar dos detalhes)
  const filterSig = `${tab}|${q}|${selLaunchers.join(",")}|${selGenres.join(",")}|${onlyMeasured}|${onlyOptimized}|${onlyWithCover}|${showHidden}|${sort}|${group}`;
  useEffect(() => {
    if (filterSigRef.current !== null && filterSigRef.current !== filterSig) {
      setPage(1);
    }
    filterSigRef.current = filterSig;
  }, [filterSig]);

  useEffect(() => {
    if (page > totalPages) setPage(totalPages);
  }, [page, totalPages]);

  const goToPage = useCallback(
    (next: number) => {
      const clamped = Math.max(1, Math.min(totalPages, next));
      if (clamped === safePage) return;
      setPageDir(clamped > safePage ? "next" : "prev");
      setMorphed(false);
      setPage(clamped);
      setPageAnimKey((k) => k + 1);
    },
    [safePage, totalPages],
  );

  // Atalhos PageDown / PageUp para trocar de página rapidamente sem rolar a tela
  useEffect(() => {
    if (totalPages <= 1 || adding) return;
    const onKey = (e: KeyboardEvent) => {
      const tag = (document.activeElement?.tagName || "").toLowerCase();
      if (tag === "input" || tag === "textarea" || tag === "select") return;
      if (e.key === "PageDown") {
        e.preventDefault();
        goToPage(safePage + 1);
      } else if (e.key === "PageUp") {
        e.preventDefault();
        goToPage(safePage - 1);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [totalPages, adding, safePage, goToPage]);

  const displayed = useMemo(
    () => (list.length > 0 ? list.slice(pageStart, pageStart + pageSize) : []),
    [list, pageStart, pageSize],
  );
  const displayedOutside = useMemo(
    () =>
      list.length === 0
        ? outsideMatches.slice(pageStart, pageStart + pageSize)
        : outsideMatches.slice(0, 28),
    [list.length, outsideMatches, pageStart, pageSize],
  );

  const groupedSections = useMemo(() => {
    if (group === "none") return null;
    const map = new Map<string, Game[]>();
    for (const g of displayed) {
      let key = "Outros";
      if (group === "launcher") key = g.launcher;
      else if (group === "install") key = isGameInstalled(g) ? "Instalados" : "Não instalados";
      else if (group === "genre") key = g.genres?.[0] || "Sem gênero";
      else if (group === "optimized") key = isGameInstalled(g) && optimizedProfiles[g.id] ? "Otimizados pelo VONRYX" : "Sem perfil aplicado";
      else if (group === "letter") {
        const ch = (g.name.trim()[0] || "#").toUpperCase();
        key = /[A-Z]/.test(ch) ? ch : "#";
      }
      const arr = map.get(key) || [];
      arr.push(g);
      map.set(key, arr);
    }
    const entries = [...map.entries()];
    if (group === "install") {
      entries.sort((a, b) => (a[0] === "Instalados" ? -1 : b[0] === "Instalados" ? 1 : 0));
    } else if (group === "optimized") {
      entries.sort((a, b) => (a[0].startsWith("Otimizados") ? -1 : b[0].startsWith("Otimizados") ? 1 : 0));
    } else if (group === "letter") {
      entries.sort((a, b) => a[0].localeCompare(b[0]));
    } else {
      entries.sort((a, b) => b[1].length - a[1].length || a[0].localeCompare(b[0], "pt-BR"));
    }
    return entries;
  }, [displayed, group, optimizedProfiles]);

  const clearAllFilters = () => {
    setSelLaunchers([]);
    setSelGenres([]);
    setOnlyMeasured(false);
    setOnlyOptimized(false);
    setOnlyWithCover(false);
    setShowHidden(false);
    setQ("");
  };

  const toggleItem = (cur: string[], val: string, setter: (v: string[]) => void) => {
    setter(cur.includes(val) ? cur.filter((x) => x !== val) : [...cur, val]);
  };

  const saveCurrentPreset = () => {
    const name = presetDraft.trim();
    if (!name) return;
    const next: FilterPreset[] = [
      ...presets.filter((p) => p.name.toLowerCase() !== name.toLowerCase()),
      {
        id: `p_${Date.now()}`,
        name,
        tab,
        launchers: selLaunchers,
        genres: selGenres,
        onlyMeasured,
        onlyOptimized,
        onlyWithCover,
        sort,
        group,
      },
    ];
    setPresets(next);
    saveFilterPresets(next);
    setPresetDraft("");
    notify(`Preset "${name}" salvo`);
  };

  const applyPreset = (p: FilterPreset) => {
    setTab(p.tab);
    setSelLaunchers(p.launchers);
    setSelGenres(p.genres);
    setOnlyMeasured(p.onlyMeasured);
    setOnlyOptimized(p.onlyOptimized);
    setOnlyWithCover(p.onlyWithCover);
    setSort(p.sort);
    setGroup(p.group);
  };

  const deletePreset = (id: string) => {
    const next = presets.filter((p) => p.id !== id);
    setPresets(next);
    saveFilterPresets(next);
  };

  useEffect(() => {
    if (!adding) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !saveBusy && !picking && setAdding(false);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [adding, saveBusy, picking]);

  const switchView = (next: "grid" | "list") => {
    if (next === view) return;
    localStorage.setItem("vonryx-games-view", next);
    const doc = document as DocWithVT;
    if (animations && displayed.length <= 48 && typeof doc.startViewTransition === "function") {
      doc.startViewTransition(() => {
        flushSync(() => {
          setMorphed(true);
          setView(next);
        });
      });
    } else {
      setMorphed(false);
      setView(next);
    }
  };

  const switchCardSize = (next: CardSize) => {
    if (next === cardSize) return;
    localStorage.setItem("vonryx-card-size", next);
    const doc = document as DocWithVT;
    if (animations && view === "grid" && displayed.length <= 48 && typeof doc.startViewTransition === "function") {
      doc.startViewTransition(() => {
        flushSync(() => {
          setMorphed(true);
          setCardSize(next);
        });
      });
    } else {
      setMorphed(false);
      setCardSize(next);
    }
  };

  useEffect(() => {
    setMorphed(false);
  }, [tab, group]);

  const rescan = async () => {
    setBusy(true);
    const prevInst = counts.installed;
    try {
      const [updated] = await Promise.all([
        api.syncLibraries(),
        Promise.resolve(onStop()),
        Promise.resolve(refreshOptimizedGames()),
        new Promise((r) => setTimeout(r, 380)),
      ]);
      setGames(updated);
      const nextInst = updated.filter((g) => isGameInstalled(g)).length;
      const diff = nextInst - prevInst;
      notify(
        diff > 0
          ? `+${diff} instalado(s) · ${nextInst} instalados e ${updated.length - nextInst} na conta`
          : `Biblioteca sincronizada · ${nextInst} instalados · ${updated.length} no total`
      );
    } catch (e) {
      notify(String(e), true);
    } finally {
      setBusy(false);
    }
  };

  const pickExe = async () => {
    if (picking) return;
    setPicking(true);
    try {
      const picked = await api.pickGameExe();
      if (!picked) return;
      setNewPath(picked);
      if (!newName.trim()) {
        const parts = picked.split(/[\\/]/).filter(Boolean);
        const file = (parts[parts.length - 1] || "").replace(/\.exe$/i, "");
        const folder = parts.length >= 2 ? parts[parts.length - 2] : "";
        const generic = /^(bin|bin64|x64|x86|win64|win32|binaries|shipping|game|retail|release)$/i.test(folder);
        setNewName(!generic && folder.length > 2 ? folder : file);
      }
    } catch (e) {
      notify(String(e), true);
    } finally {
      setPicking(false);
    }
  };

  const saveCustom = async () => {
    setSaveBusy(true);
    try {
      const updated = await api.addCustomGame(newName, newPath);
      setGames(updated);
      setAdding(false);
      setNewName("");
      setNewPath("");
      notify("Jogo adicionado à biblioteca");
    } catch (e) {
      notify(String(e), true);
    } finally {
      setSaveBusy(false);
    }
  };

  const itemStyle = (g: Game, idx: number): CSSProperties => ({
    ...(!morphed && idx < 48 ? ({ "--i": Math.min(idx, 18) } as CSSProperties) : {}),
    ...(animations && idx < 24 && displayed.length <= 48 ? ({ viewTransitionName: vtId(g.id) } as CSSProperties) : {}),
  });

  const stageSwapClass = !morphed && pageAnimKey > 0 ? `lib-stage-swap dir-${pageDir}` : "";

  const renderItems = (items: Game[], stageKey?: string) =>
    view === "grid" ? (
      <div key={stageKey} className={`games size-${cardSize} ${stageSwapClass}`}>
        {items.map((g, idx) => {
          const inst = isGameInstalled(g);
          const live = cap?.active && cap.game_name === g.name;
          const opt = inst ? optimizedProfiles[g.id] : undefined;
          const fav = favIds.has(g.id);
          const meta = gameMetaLine(g);
          const gSess = byGame[g.id] || [];
          const pt = fmtPlaytime(g.playtime_mins);
          return (
            <div
              key={g.id}
              className={`gcard clickable ${!morphed && idx < 48 ? (pageAnimKey > 0 ? "swap-in" : "stagger") : ""} ${live ? "live" : ""} ${opt ? "optimized" : ""} ${!inst ? "uninstalled" : ""}`}
              style={itemStyle(g, idx)}
              onClick={() => onOpen(g.id)}
            >
              <div className={`cover ${g.cover_url ? "" : "fallback"} ${opt ? "has-opt" : ""}`}>
                {g.cover_url && <img className="cover-img" src={g.cover_url} alt="" loading="lazy" decoding="async" />}
                <span className="cover-badge">{g.launcher}</span>
                {opt ? (
                  <span className="cover-opt" title={`Otimizado pelo VONRYX · Perfil ${presetName(opt.preset)}`}>
                    {Ui.zapXs}
                    {presetName(opt.preset)}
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
                  {fav ? Ui.starFillXs : Ui.starXs}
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
                  ) : gSess.length ? (
                    `${gSess.length} ${gSess.length === 1 ? "sessão" : "sessões"}`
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
        })}
      </div>
    ) : (
      <div key={stageKey} className={`games-list ${stageSwapClass}`}>
        {items.map((g, idx) => {
          const inst = isGameInstalled(g);
          const live = cap?.active && cap.game_name === g.name;
          const opt = inst ? optimizedProfiles[g.id] : undefined;
          const fav = favIds.has(g.id);
          const meta = gameMetaLine(g);
          const gSess = byGame[g.id] || [];
          const last = gSess[0]?.metrics;
          const pt = fmtPlaytime(g.playtime_mins);
          const mainStat = last
            ? isGpuOnly(last)
              ? `${fmt(last.gpu_busy_pct!, 1)}% GPU`
              : `${fmt(gameplayStats(last).avg, 1)} FPS`
            : null;
          return (
            <div
              key={g.id}
              className={`card grow-row clickable ${!morphed && idx < 48 ? (pageAnimKey > 0 ? "swap-in" : "stagger") : ""} ${live ? "live" : ""} ${opt ? "optimized" : ""} ${!inst ? "uninstalled" : ""}`}
              style={itemStyle(g, idx)}
              onClick={() => onOpen(g.id)}
            >
              <div className={`thumb ${g.cover_url ? "" : "fallback"}`}>
                {g.cover_url ? (
                  <img className="thumb-img" src={g.cover_url} alt="" loading="lazy" decoding="async" />
                ) : (
                  <span>{g.name.slice(0, 2).toUpperCase()}</span>
                )}
              </div>
              <div className="grow">
                <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
                  <b className="grow-name">{g.name}</b>
                  <span className="tag">{g.launcher}</span>
                  {!inst && <span className="tag">Não instalado</span>}
                  {opt && <span className="tag applied">{Ui.zapXs} {presetName(opt.preset)}</span>}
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
                    <small>{gSess.length} {gSess.length === 1 ? "sessão" : "sessões"}</small>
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
                {fav ? Ui.starFillXs : Ui.starXs}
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
        })}
      </div>
    );

  return (
    <>
      <div className="page-head">
        <div>
          <div className="kicker">Biblioteca</div>
          <h1>
            {counts.installed} {counts.installed === 1 ? "jogo instalado" : "jogos instalados"}
          </h1>
          <p className="page-sub">
            {counts.optimized > 0 && (
              <>
                <span className="inline-stat c-grn" style={{ fontWeight: 500 }}>
                  {Ui.zapXs}
                  {counts.optimized} {counts.optimized === 1 ? "otimizado" : "otimizados"}
                </span>
                <span>·</span>
              </>
            )}
            {counts.uninstalled > 0 ? (
              <span>{counts.uninstalled} não instalados nas suas lojas · {counts.total} no catálogo</span>
            ) : (
              <span>Selecione um jogo para otimizar ou acompanhar FPS</span>
            )}
          </p>
        </div>
        <div className="row">
          <button className="btn accent" onClick={() => setAdding(true)}>
            {Ui.plus}
            Adicionar
          </button>
          <button className="btn ghost" title="Sincronizar bibliotecas, jogos não instalados e sessões" onClick={rescan} disabled={busy}>
            <span className={busy ? "spin" : ""} style={{ display: "inline-flex" }}>{Ui.refresh}</span>
            {busy ? "Sincronizando…" : "Sincronizar"}
          </button>
        </div>
      </div>

      <div className="lib-toolbar">
        <div className="lib-bar-row">
          <div className="lib-tabs" role="tablist" aria-label="Filtro rápido de status">
            {(
              [
                ["installed", "Instalados", counts.installed],
                ["all", "Todos", counts.total],
                ["uninstalled", "Não instalados", counts.uninstalled],
                ["optimized", "Otimizados", counts.optimized],
                ["favorites", "Favoritos", counts.favorites],
              ] as const
            ).map(([id, label, cnt]) => (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={tab === id}
                className={`lib-tab ${tab === id ? "on" : ""}`}
                onClick={() => setTab(id)}
              >
                <span>{label}</span>
                <em>{cnt}</em>
              </button>
            ))}
          </div>

          <div className="lib-controls">
            <div className="search-wrap">
              <input
                className="search"
                placeholder="Buscar em toda a biblioteca…"
                value={q}
                onChange={(e) => setQ(e.target.value)}
              />
              {q && (
                <button type="button" className="search-clear" aria-label="Limpar busca" onClick={() => setQ("")}>
                  {Ui.close}
                </button>
              )}
            </div>

            <button
              type="button"
              className={`btn ${showFilters || activeFilterCount > 0 ? "accent" : "ghost"}`}
              onClick={() => setShowFilters((v) => !v)}
              title="Abrir painel de filtros por loja, gênero, status e presets"
            >
              {Ui.filter}
              Filtros
              {activeFilterCount > 0 && <span className="filter-badge">{activeFilterCount}</span>}
            </button>

            <select
              className="lib-select"
              aria-label="Ordenar por"
              title="Ordenar jogos"
              value={sort}
              onChange={(e) => setSort(e.target.value as LibSort)}
            >
              <option value="name_asc">Ordenar: Nome (A–Z)</option>
              <option value="name_desc">Ordenar: Nome (Z–A)</option>
              <option value="last_session">Ordenar: Última sessão</option>
              <option value="fps_desc">Ordenar: Maior FPS</option>
              <option value="playtime_desc">Ordenar: Mais jogados</option>
              <option value="year_desc">Ordenar: Mais recentes</option>
              <option value="year_asc">Ordenar: Mais antigos</option>
              <option value="launcher">Ordenar: Loja</option>
            </select>

            <select
              className="lib-select"
              aria-label="Agrupar por"
              title="Agrupar jogos"
              value={group}
              onChange={(e) => setGroup(e.target.value as LibGroup)}
            >
              <option value="none">Agrupar: Nenhum</option>
              <option value="launcher">Agrupar: Loja</option>
              <option value="install">Agrupar: Instalação</option>
              <option value="genre">Agrupar: Gênero</option>
              <option value="letter">Agrupar: Letra (A–Z)</option>
              <option value="optimized">Agrupar: Otimização</option>
            </select>

            {view === "grid" && (
              <div className={`size-seg size-${cardSize}`} role="group" aria-label="Tamanho dos cards">
                <span className="size-seg-slider" />
                {(
                  [
                    ["sm", "P", "Cards pequenos"],
                    ["md", "M", "Cards médios"],
                    ["lg", "G", "Cards grandes"],
                  ] as const
                ).map(([sz, shortLbl, tip]) => (
                  <button
                    key={sz}
                    type="button"
                    className={cardSize === sz ? "on" : ""}
                    title={tip}
                    aria-label={tip}
                    aria-pressed={cardSize === sz}
                    onClick={() => switchCardSize(sz)}
                  >
                    {shortLbl}
                  </button>
                ))}
              </div>
            )}

            <div className={`seg ${view === "list" ? "is-list" : ""}`} role="group" aria-label="Modo de exibição">
              <span className="seg-slider" />
              <button className={view === "grid" ? "on" : ""} title="Visualizar em grade" onClick={() => switchView("grid")}>
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5">
                  <rect x="2" y="2" width="4.8" height="4.8" rx="1" />
                  <rect x="9.2" y="2" width="4.8" height="4.8" rx="1" />
                  <rect x="2" y="9.2" width="4.8" height="4.8" rx="1" />
                  <rect x="9.2" y="9.2" width="4.8" height="4.8" rx="1" />
                </svg>
              </button>
              <button className={view === "list" ? "on" : ""} title="Visualizar em lista" onClick={() => switchView("list")}>
                <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round">
                  <path d="M2.5 4h11M2.5 8h11M2.5 12h11" />
                </svg>
              </button>
            </div>

            {totalPages > 1 && (
              <div className="mini-pager" role="navigation" aria-label="Paginação rápida">
                <button
                  type="button"
                  disabled={safePage <= 1}
                  title="Página anterior (PageUp)"
                  aria-label="Página anterior"
                  onClick={() => goToPage(safePage - 1)}
                >
                  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
                    <path d="M9.75 3.75L5.5 8l4.25 4.25" />
                  </svg>
                </button>
                <span className="mini-pager-pos" title={`Exibindo ${pageStart + 1}–${pageEnd} de ${activePool.length}`}>
                  <b>{safePage}</b>/{totalPages}
                </span>
                <button
                  type="button"
                  disabled={safePage >= totalPages}
                  title="Próxima página (PageDown)"
                  aria-label="Próxima página"
                  onClick={() => goToPage(safePage + 1)}
                >
                  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
                    <path d="M6.25 3.75L10.5 8l-4.25 4.25" />
                  </svg>
                </button>
              </div>
            )}
          </div>
        </div>

        {(presets.length > 0 || activeFilterCount > 0 || q) && (
          <div className="preset-strip">
            {presets.map((p) => (
              <span key={p.id} className="preset-pill">
                <button type="button" onClick={() => applyPreset(p)} title="Aplicar filtro salvo">
                  {Ui.starXs}
                  {p.name}
                </button>
                <button type="button" className="preset-del" title="Remover preset" aria-label="Remover preset" onClick={() => deletePreset(p.id)}>
                  {Ui.close}
                </button>
              </span>
            ))}
            {selLaunchers.map((l) => (
              <button key={`l:${l}`} type="button" className="fchip on" onClick={() => toggleItem(selLaunchers, l, setSelLaunchers)}>
                {l}
                {Ui.close}
              </button>
            ))}
            {selGenres.map((gn) => (
              <button key={`g:${gn}`} type="button" className="fchip on" onClick={() => toggleItem(selGenres, gn, setSelGenres)}>
                {gn}
                {Ui.close}
              </button>
            ))}
            {(activeFilterCount > 0 || q) && (
              <button type="button" className="btn link sm" style={{ marginLeft: 4 }} onClick={clearAllFilters}>
                Limpar filtros
              </button>
            )}
          </div>
        )}

        {showFilters && (
          <div className="filter-panel">
            <div className="filter-sec">
              <div className="filter-sec-label">Lojas e integrações</div>
              <div className="filter-chips">
                {launcherOptions.map(([l, cnt]) => {
                  const on = selLaunchers.includes(l);
                  return (
                    <button key={l} type="button" className={`fchip ${on ? "on" : ""}`} onClick={() => toggleItem(selLaunchers, l, setSelLaunchers)}>
                      <span>{l}</span>
                      <em>{cnt}</em>
                    </button>
                  );
                })}
              </div>
            </div>

            {genreOptions.length > 0 && (
              <div className="filter-sec">
                <div className="filter-sec-label">Gêneros</div>
                <div className="filter-chips">
                  {genreOptions.map(([gn, cnt]) => {
                    const on = selGenres.includes(gn);
                    return (
                      <button key={gn} type="button" className={`fchip ${on ? "on" : ""}`} onClick={() => toggleItem(selGenres, gn, setSelGenres)}>
                        <span>{gn}</span>
                        <em>{cnt}</em>
                      </button>
                    );
                  })}
                </div>
              </div>
            )}

            <div className="filter-sec">
              <div className="filter-sec-label">Estado</div>
              <div className="filter-chips">
                <button type="button" className={`fchip ${onlyMeasured ? "on" : ""}`} onClick={() => setOnlyMeasured((v) => !v)}>
                  Com medições de FPS
                </button>
                <button type="button" className={`fchip ${onlyOptimized ? "on" : ""}`} onClick={() => setOnlyOptimized((v) => !v)}>
                  Otimizados pelo VONRYX
                </button>
                <button type="button" className={`fchip ${onlyWithCover ? "on" : ""}`} onClick={() => setOnlyWithCover((v) => !v)}>
                  Somente com capa
                </button>
                {hiddenIds.size > 0 && (
                  <button type="button" className={`fchip ${showHidden ? "on" : ""}`} onClick={() => setShowHidden((v) => !v)}>
                    Mostrar ocultos ({hiddenIds.size})
                  </button>
                )}
              </div>
            </div>

            <div className="filter-foot">
              <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
                <input
                  className="label"
                  placeholder="Nome do preset (ex.: RPGs Steam)"
                  value={presetDraft}
                  onChange={(e) => setPresetDraft(e.target.value)}
                  onKeyDown={(e) => e.key === "Enter" && saveCurrentPreset()}
                />
                <button type="button" className="btn ghost sm" disabled={!presetDraft.trim()} onClick={saveCurrentPreset}>
                  Salvar preset
                </button>
              </div>
              <div className="row" style={{ gap: 12 }}>
                <span className="mut sm">{list.length} {list.length === 1 ? "resultado" : "resultados"}</span>
                {activeFilterCount > 0 && (
                  <button type="button" className="btn ghost sm" onClick={clearAllFilters}>
                    Limpar tudo
                  </button>
                )}
              </div>
            </div>
          </div>
        )}
      </div>

      {list.length === 0 && outsideMatches.length === 0 ? (
        <div className="empty">
          {games.length === 0
            ? "Nenhum jogo encontrado ainda. Clique em Sincronizar ou adicione um executável manualmente."
            : "Nenhum jogo corresponde à pesquisa ou aos filtros atuais."}
          {(activeFilterCount > 0 || q || tab !== "all") && (
            <div style={{ marginTop: 12 }}>
              <button
                type="button"
                className="btn ghost sm"
                onClick={() => {
                  clearAllFilters();
                  setTab("all");
                }}
              >
                Mostrar todos os jogos
              </button>
            </div>
          )}
        </div>
      ) : (
        <>
          {list.length > 0 &&
            (groupedSections ? (
              <div key={`grp-${safePage}-${pageAnimKey}`} className={`lib-groups ${stageSwapClass}`}>
                {groupedSections.map(([heading, items]) => (
                  <section key={heading}>
                    <div className="lib-group-head">
                      <b>{heading}</b>
                      <span>{items.length}</span>
                    </div>
                    {renderItems(items)}
                  </section>
                ))}
              </div>
            ) : (
              renderItems(displayed, `pg-${safePage}-${pageAnimKey}`)
            ))}

          {outsideMatches.length > 0 && (
            <div className="global-search-sec">
              <div className="global-search-bar">
                <span>
                  {list.length === 0 ? (
                    <>
                      Nenhum jogo no filtro atual — exibindo <b>{outsideMatches.length}</b>{" "}
                      {outsideMatches.length === 1 ? "resultado" : "resultados"} de toda a biblioteca
                    </>
                  ) : (
                    <>
                      Também encontrados fora do filtro atual (<b>{outsideMatches.length}</b>)
                    </>
                  )}
                </span>
                <button
                  type="button"
                  className="btn ghost sm"
                  onClick={() => {
                    setSelLaunchers([]);
                    setSelGenres([]);
                    setOnlyMeasured(false);
                    setOnlyOptimized(false);
                    setOnlyWithCover(false);
                    setTab("all");
                  }}
                >
                  Ver todos os jogos
                </button>
              </div>
              {renderItems(displayedOutside, list.length === 0 ? `out-${safePage}-${pageAnimKey}` : undefined)}
            </div>
          )}
        </>
      )}

      {totalPages > 1 && (
        <nav className="lib-pager" aria-label="Navegação por páginas da biblioteca">
          <div className="lib-pager-info">
            Mostrando <b>{fmt(pageStart + 1)}–{fmt(pageEnd)}</b> de <b>{fmt(activePool.length)}</b> jogos
          </div>

          <div className="lib-pager-controls">
            <button
              type="button"
              className="btn ghost sm"
              disabled={safePage <= 1}
              onClick={() => goToPage(safePage - 1)}
            >
              <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
                <path d="M9.75 3.75L5.5 8l4.25 4.25" />
              </svg>
              Anterior
            </button>

            <div className="lib-pager-nums">
              {buildPageTokens(safePage, totalPages).map((tok, i) =>
                tok === "dots" ? (
                  <span key={`d-${i}`} className="lib-pager-dots">…</span>
                ) : (
                  <button
                    key={tok}
                    type="button"
                    className={`lib-pager-num ${tok === safePage ? "on" : ""}`}
                    aria-current={tok === safePage ? "page" : undefined}
                    onClick={() => goToPage(tok)}
                  >
                    {tok}
                  </button>
                ),
              )}
            </div>

            <button
              type="button"
              className="btn primary sm"
              disabled={safePage >= totalPages}
              onClick={() => goToPage(safePage + 1)}
            >
              Próxima
              <svg className="ui-ic sm" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round">
                <path d="M6.25 3.75L10.5 8l-4.25 4.25" />
              </svg>
            </button>
          </div>
        </nav>
      )}

      {adding &&
        createPortal(
          <div
            className="modal-bg"
            onMouseDown={(e) => {
              if (e.target === e.currentTarget && !saveBusy && !picking) setAdding(false);
            }}
          >
            <div className="card modal">
              <div className="row between" style={{ marginBottom: 4 }}>
                <div>
                  <div className="kicker">Biblioteca</div>
                  <h2>Adicionar jogo</h2>
                </div>
                <button className="btn ghost icon-btn" aria-label="Fechar" title="Fechar (Esc)" disabled={saveBusy || picking} onClick={() => setAdding(false)}>{Ui.close}</button>
              </div>
              <p className="mut sm">Escolha o executável (.exe) do jogo ou cole o caminho da pasta de instalação</p>

              <div className="field">
                <label htmlFor="gpath">Executável (.exe) ou pasta do jogo</label>
                <div className="row">
                  <input
                    id="gpath"
                    className="grow"
                    value={newPath}
                    onChange={(e) => setNewPath(e.target.value)}
                    onKeyDown={(e) => e.key === "Enter" && !saveBusy && !picking && newPath.trim() && saveCustom()}
                  />
                  <button className="btn" type="button" disabled={saveBusy || picking} onClick={pickExe}>
                    {picking ? "Abrindo…" : "Selecionar .exe"}
                  </button>
                </div>
              </div>

              <div className="field">
                <label htmlFor="gname">Nome do jogo</label>
                <input
                  id="gname"
                  value={newName}
                  onChange={(e) => setNewName(e.target.value)}
                  onKeyDown={(e) => e.key === "Enter" && !saveBusy && !picking && newPath.trim() && saveCustom()}
                />
              </div>

              <div className="row" style={{ justifyContent: "flex-end", marginTop: 6 }}>
                <button className="btn ghost" disabled={saveBusy || picking} onClick={() => setAdding(false)}>Cancelar</button>
                <button className="btn primary" style={{ height: 36 }} disabled={saveBusy || picking || !newPath.trim()} onClick={saveCustom}>
                  {saveBusy ? "Salvando…" : "Adicionar jogo"}
                </button>
              </div>
            </div>
          </div>,
          document.querySelector(".window") ?? document.body,
        )}
    </>
  );
}

function pctDelta(cur: number, base: number): number | null {
  if (!base || base <= 0) return null;
  return ((cur - base) / base) * 100;
}

function TelemetryChart({ primary, baseline }: { primary: Session; baseline: Session | null }) {
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const [inGameOnly, setInGameOnly] = useState(true);
  const svgRef = useRef<SVGSVGElement | null>(null);
  const [chartW, setChartW] = useState(900);

  useEffect(() => {
    const el = svgRef.current;
    if (!el) return;
    const measure = () => {
      const w = Math.round(el.getBoundingClientRect().width);
      if (w >= 320) setChartW(w);
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const gpuMode = isGpuOnly(primary.metrics);
  const pStats = gameplayStats(primary.metrics);
  const bStats = baseline && baseline.id !== primary.id ? gameplayStats(baseline.metrics) : null;
  const hasMenuSpikes = !gpuMode && (pStats.trimmed || !!bStats?.trimmed);
  const pData = !gpuMode && inGameOnly && pStats.filtered.length >= 2 ? pStats.filtered : primary.metrics.timeline;
  const bData =
    baseline && baseline.id !== primary.id
      ? !gpuMode && inGameOnly && bStats && bStats.filtered.length >= 2
        ? bStats.filtered
        : baseline.metrics.timeline
      : [];
  if (pData.length < 2) return null;

  const unit = gpuMode ? "% GPU" : "FPS";
  const W = chartW, H = 256, PX = 16, PY = 20;
  const all = [...pData, ...bData];
  const maxV = gpuMode ? Math.min(100, Math.max(...all, 80) * 1.1) : Math.max(...all) * 1.12;
  const minV = gpuMode ? 0 : Math.max(0, Math.min(...all) * 0.78);
  const span = Math.max(10, maxV - minV);

  const toPts = (arr: number[]) =>
    arr.map((v, i) => ({
      x: PX + (i / Math.max(1, arr.length - 1)) * (W - PX * 2),
      y: H - PY - ((v - minV) / span) * (H - PY * 2),
      v,
    }));

  const pPts = toPts(pData);
  const bPts = bData.length >= 2 ? toPts(bData) : [];
  const line = (pts: { x: number; y: number }[]) =>
    pts.map((p, i) => `${i ? "L" : "M"}${p.x.toFixed(1)},${p.y.toFixed(1)}`).join("");

  const pLine = line(pPts);
  const pArea = `${pLine} L${pPts[pPts.length - 1].x.toFixed(1)},${H - PY} L${pPts[0].x.toFixed(1)},${H - PY} Z`;
  const hPt = hoverIdx !== null ? pPts[Math.min(hoverIdx, pPts.length - 1)] : null;
  const hSec = hoverIdx !== null && primary.metrics.duration_s > 0
    ? Math.round((hoverIdx / Math.max(1, pData.length - 1)) * primary.metrics.duration_s)
    : null;

  return (
    <div className="card gdetail-chart stagger" style={stagger(4)}>
      <div className="row between" style={{ marginBottom: 12 }}>
        <div className="row" style={{ gap: 12, flexWrap: "wrap" }}>
          <h3 style={{ margin: 0 }}>{gpuMode ? "Telemetria de Uso de GPU (%)" : "Telemetria de FPS"}</h3>
          <span className="legend-pill primary">
            <i /> {primary.label || "Última sessão"}
          </span>
          {bPts.length > 0 && baseline && (
            <span className="legend-pill base">
              <i /> {baseline.label || "1ª sessão (Antes)"}
            </span>
          )}
          {hasMenuSpikes && (
            <button
              type="button"
              className={`tag clickable ${inGameOnly ? "auto" : ""}`}
              style={{ cursor: "pointer" }}
              onClick={() => {
                setHoverIdx(null);
                setInGameOnly((v) => !v);
              }}
              title="Alterna entre apenas gameplay (sem picos de menu/loading) e a sessão bruta inteira"
            >
              {inGameOnly ? "in-game" : "Sessão completa"}
            </button>
          )}
        </div>
        <div className="chart-readout">
          {hPt ? (
            <>
              {hSec !== null && <span className="mut">{Math.floor(hSec / 60)}:{String(hSec % 60).padStart(2, "0")} · </span>}
              <b className="c-cyan">{fmt(hPt.v, 1)} {unit}</b>
            </>
          ) : (
            <span className="mut">Passe o mouse para inspecionar</span>
          )}
        </div>
      </div>

      <svg
        ref={svgRef}
        className="tchart"
        viewBox={`0 0 ${W} ${H}`}
        onMouseMove={(e) => {
          const svg = e.currentTarget;
          const ctm = svg.getScreenCTM();
          let svgX: number;
          if (ctm) {
            const pt = svg.createSVGPoint();
            pt.x = e.clientX;
            pt.y = e.clientY;
            svgX = pt.matrixTransform(ctm.inverse()).x;
          } else {
            const rect = svg.getBoundingClientRect();
            svgX = ((e.clientX - rect.left) / Math.max(1, rect.width)) * W;
          }
          const innerW = Math.max(1, W - PX * 2);
          const ratio = Math.max(0, Math.min(1, (svgX - PX) / innerW));
          setHoverIdx(Math.round(ratio * (pData.length - 1)));
        }}
        onMouseLeave={() => setHoverIdx(null)}
      >
        <defs>
          <linearGradient id="tgArea" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="var(--cyan)" stopOpacity="0.18" />
            <stop offset="100%" stopColor="var(--cyan)" stopOpacity="0" />
          </linearGradient>
        </defs>

        {[0, 0.5, 1].map((f, idx) => {
          const y = PY + f * (H - PY * 2);
          const val = maxV - f * span;
          return (
            <g key={idx}>
              <line x1={PX} x2={W - PX} y1={y} y2={y} stroke="var(--chart-grid)" />
              <text x={PX + 4} y={y - 6} fill="var(--chart-axis)" fontSize="11" fontFamily="JetBrains Mono, monospace">
                {Math.round(val)} {unit}
              </text>
            </g>
          );
        })}

        {bPts.length > 0 && (
          <path d={line(bPts)} fill="none" stroke="var(--chart-base)" strokeWidth="1.5" strokeDasharray="4 4" vectorEffect="non-scaling-stroke" />
        )}
        <path d={pArea} fill="url(#tgArea)" />
        <path d={pLine} fill="none" stroke="var(--cyan)" strokeWidth="2" vectorEffect="non-scaling-stroke" />

        {hPt && (
          <g>
            <line x1={hPt.x} x2={hPt.x} y1={PY} y2={H - PY} stroke="var(--line-hi)" strokeDasharray="3 3" />
            <circle cx={hPt.x} cy={hPt.y} r="4.5" fill="var(--cyan)" stroke="var(--bg-chrome)" strokeWidth="2" />
          </g>
        )}
      </svg>
    </div>
  );
}

type OptPresetId = "quality" | "recommended" | "fps";

const OPT_PRESETS: { id: OptPresetId; label: string }[] = [
  { id: "quality", label: "Qualidade" },
  { id: "recommended", label: "Equilibrado" },
  { id: "fps", label: "Máximo FPS" },
];

const normalizeOptPreset = (p: string | null | undefined): OptPresetId =>
  p === "fps" ? "fps" : p === "quality" ? "quality" : "recommended";

const presetName = (p: string | null | undefined) =>
  p === "fps" ? "Máximo FPS" : p === "quality" ? "Qualidade" : "Equilibrado";

function fmtOptDate(iso?: string | null): string | null {
  if (!iso) return null;
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return null;
  const day = d.toLocaleDateString("pt-BR", { day: "2-digit", month: "2-digit" });
  const time = d.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
  return `${day} às ${time}`;
}

const PRESET_BENEFIT: Record<OptPresetId, string> = {
  quality: "Prioriza fidelidade visual com frametime estável",
  recommended: "Calibrado para o seu hardware buscando alta fluidez e qualidade visual",
  fps: "Prioriza taxa de quadros e menor tempo de resposta",
};

function GameOptimizerCard({
  game, appliedProfile, notify, refreshOptimizedGames, refreshSessions,
}: {
  game: Game; appliedProfile?: OptimizedGameProfile; notify: (m: string, e?: boolean) => void;
  refreshOptimizedGames: () => void; refreshSessions: () => void;
}) {
  const [requestedPreset, setRequestedPreset] = useState<OptPresetId | "auto">(() =>
    appliedProfile?.preset ? normalizeOptPreset(appliedProfile.preset) : "auto",
  );
  const [plan, setPlan] = useState<GameOptimizationPlan | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<"apply" | "revert" | null>(null);

  useEffect(() => {
    let alive = true;
    setLoading(true);
    api.getGameOptimization(game.id, requestedPreset)
      .then((p) => {
        if (!alive) return;
        setPlan(p);
      })
      .catch((e) => { if (alive) notify(String(e), true); })
      .finally(() => { if (alive) setLoading(false); });
    return () => { alive = false; };
  }, [game.id, requestedPreset]);

  const activePreset: OptPresetId = plan
    ? normalizeOptPreset(plan.preset)
    : requestedPreset === "auto"
      ? normalizeOptPreset(appliedProfile?.preset)
      : requestedPreset;

  const apply = async () => {
    setBusy("apply");
    try {
      const res = await api.applyGameOptimization(game.id, activePreset);
      setPlan(res.plan);
      refreshOptimizedGames();
      refreshSessions();
      notify(res.message);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setBusy(null);
    }
  };

  const revert = async () => {
    setBusy("revert");
    try {
      const res = await api.revertGameOptimization(game.id, activePreset);
      setPlan(res.plan);
      refreshOptimizedGames();
      notify(res.message);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setBusy(null);
    }
  };

  if (loading && !plan) {
    return (
      <div className="card opt-card stagger" style={stagger(1)}>
        <div className="mut sm">Analisando a melhor opção para {game.name}…</div>
      </div>
    );
  }
  if (!plan) return null;

  const pending = plan.changes.filter((c) => c.changed);
  const savedPreset = plan.has_backup ? normalizeOptPreset(plan.applied_preset) : null;
  const bestPreset = normalizeOptPreset(plan.recommended_preset);
  const viewingSaved = savedPreset !== null && savedPreset === activePreset;
  const viewingBest = activePreset === bestPreset;
  const savedAtLabel = fmtOptDate(plan.applied_at ?? appliedProfile?.applied_at);

  const summaryText = !plan.supported
    ? "Perfil dedicado em preparação — clique em Jogar e medir para acompanhar seu FPS real em jogo"
    : viewingBest && plan.recommended_reason
      ? plan.recommended_reason
      : PRESET_BENEFIT[activePreset];

  const actionNote = !plan.config_found
    ? "Reversível em 1 clique · feche o jogo antes de aplicar"
    : viewingSaved && pending.length === 0
      ? "Backup original guardado · reversível em 1 clique"
      : viewingSaved && pending.length > 0
        ? `${pending.length} ajuste(s) alterado(s) pelo jogo · 1 clique para reaplicar`
        : savedPreset
          ? `Perfil ativo agora: ${presetName(savedPreset)} · feche o jogo antes de trocar`
          : !viewingBest
            ? `Melhor opção para este jogo: ${presetName(bestPreset)} · reversível`
            : "Reversível em 1 clique · feche o jogo antes de aplicar";

  return (
    <div className={`card opt-card stagger ${plan.has_backup ? "is-optimized" : ""}`} style={stagger(1)}>
      <div className="opt-head">
        <div className="grow">
          <div className="row" style={{ gap: 8, marginBottom: 4, flexWrap: "wrap" }}>
            <span className="kicker">
              {plan.supported ? "Otimizador" : "Monitoramento"}
            </span>
            {plan.has_backup ? (
              <>
                <span className="tag applied">
                  {Ui.checkXs}
                  Perfil salvo · {presetName(plan.applied_preset)}
                </span>
                {savedAtLabel && <span className="opt-saved-at">salvo em {savedAtLabel}</span>}
              </>
            ) : (
              plan.supported && (
                <span className="tag best">
                  {Ui.starXs}
                  Melhor opção · {presetName(bestPreset)}
                </span>
              )
            )}
          </div>
          <h3 className="opt-title">
            {plan.supported ? `Otimizador para ${game.name}` : `Desempenho em ${game.name}`}
          </h3>
          <p className="opt-summary">{summaryText}</p>
        </div>

        {plan.supported && (
          <div className="opt-presets" role="group" aria-label="Perfil de otimização">
            {OPT_PRESETS.map((p) => {
              const isSaved = savedPreset === p.id;
              const isBest = bestPreset === p.id;
              const isSelected = activePreset === p.id;
              return (
                <button
                  key={p.id}
                  className={`opt-preset-btn ${isSelected ? "on" : ""} ${isSaved ? "saved" : ""} ${isBest ? "best" : ""}`}
                  disabled={!!busy}
                  title={
                    isSaved
                      ? `Perfil ativo e salvo para ${game.name}`
                      : isBest
                        ? `Melhor opção recomendada para ${game.name}`
                        : `Visualizar perfil ${p.label}`
                  }
                  onClick={() => {
                    if (p.id !== activePreset) setRequestedPreset(p.id);
                  }}
                >
                  {isSaved && <span className="opt-preset-chk" aria-hidden="true">{Ui.checkXs}</span>}
                  {p.label}
                  {isBest && <span className="opt-preset-star" aria-hidden="true">{Ui.starXs}</span>}
                </button>
              );
            })}
          </div>
        )}
      </div>

      {plan.supported && (
        <div className="opt-actions-bar">
          {!plan.config_found ? (
            <div className="mut sm">
              Abra <b>{game.name}</b> uma vez para calibrar o perfil e liberar a otimização em 1 clique
            </div>
          ) : (
            <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
              {viewingSaved && pending.length === 0 ? (
                <span className="opt-done-pill">
                  {Ui.check}
                  Perfil {presetName(activePreset)} ativo e salvo
                </span>
              ) : viewingSaved ? (
                <button className="btn primary" disabled={!!busy} onClick={apply}>
                  {Ui.refresh}
                  {busy === "apply" ? "Reaplicando…" : `Reaplicar ${presetName(activePreset)}`}
                </button>
              ) : savedPreset ? (
                <button className="btn primary" disabled={!!busy} onClick={apply}>
                  {Ui.zap}
                  {busy === "apply" ? "Aplicando perfil…" : `Trocar para ${presetName(activePreset)}`}
                </button>
              ) : pending.length > 0 ? (
                <button className="btn primary" disabled={!!busy} onClick={apply}>
                  {Ui.zap}
                  {busy === "apply"
                    ? "Otimizando jogo…"
                    : viewingBest
                      ? `Aplicar melhor opção (${presetName(activePreset)})`
                      : `Otimizar (${presetName(activePreset)})`}
                </button>
              ) : (
                <span className="opt-done-pill">
                  {Ui.check}
                  Já está no padrão {presetName(activePreset)}
                </span>
              )}
              {plan.has_backup && (
                <button className="btn ghost" disabled={!!busy} onClick={revert}>
                  {busy === "revert" ? "Restaurando…" : "Restaurar padrão"}
                </button>
              )}
            </div>
          )}
          <span className="mut sm" style={{ fontSize: 12 }}>
            {actionNote}
          </span>
        </div>
      )}
    </div>
  );
}

function cssBgUrl(src: string): string {
  return `url("${src.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}")`;
}

function fileToOptimizedDataUrl(file: File, maxW: number, maxH: number): Promise<string> {
  return new Promise((resolve, reject) => {
    if (!file.type.startsWith("image/") && !/\.(png|jpe?g|webp|gif|bmp|avif)$/i.test(file.name)) {
      reject(new Error("Selecione um arquivo de imagem válido (PNG, JPG, WebP ou GIF)."));
      return;
    }
    if (file.size > 25 * 1024 * 1024) {
      reject(new Error("Imagem muito grande (máximo 25 MB)."));
      return;
    }
    const reader = new FileReader();
    reader.onerror = () => reject(new Error("Não foi possível ler o arquivo selecionado."));
    reader.onload = () => {
      const rawUrl = typeof reader.result === "string" ? reader.result : "";
      if (!rawUrl) {
        reject(new Error("Arquivo de imagem vazio."));
        return;
      }
      const img = new Image();
      img.onerror = () => reject(new Error("Formato de imagem não suportado pelo navegador."));
      img.onload = () => {
        const srcW = img.naturalWidth || img.width;
        const srcH = img.naturalHeight || img.height;
        if (!srcW || !srcH) {
          reject(new Error("Não foi possível ler as dimensões da imagem."));
          return;
        }
        const scale = Math.min(1, maxW / srcW, maxH / srcH);
        const w = Math.max(1, Math.round(srcW * scale));
        const h = Math.max(1, Math.round(srcH * scale));
        const canvas = document.createElement("canvas");
        canvas.width = w;
        canvas.height = h;
        const ctx = canvas.getContext("2d");
        if (!ctx) {
          resolve(rawUrl);
          return;
        }
        ctx.imageSmoothingEnabled = true;
        ctx.imageSmoothingQuality = "high";
        ctx.drawImage(img, 0, 0, w, h);
        let out = canvas.toDataURL("image/webp", 0.88);
        if (!out.startsWith("data:image/webp")) {
          out = canvas.toDataURL("image/jpeg", 0.88);
        }
        resolve(out);
      };
      img.src = rawUrl;
    };
    reader.readAsDataURL(file);
  });
}

function GameMetadataModal({
  game,
  onClose,
  onApplied,
  notify,
}: {
  game: Game;
  onClose: () => void;
  onApplied: (updated: Game[]) => void;
  notify: (m: string, e?: boolean) => void;
}) {
  const [query, setQuery] = useState(game.name);
  const [searching, setSearching] = useState(false);
  const [results, setResults] = useState<MetadataCandidate[]>([]);
  const [searchedOnce, setSearchedOnce] = useState(false);
  const [saving, setSaving] = useState(false);
  const [showManual, setShowManual] = useState(false);
  const [coverUrl, setCoverUrl] = useState(game.cover_url ?? "");
  const [heroUrl, setHeroUrl] = useState(game.hero_url ?? "");
  const [developer, setDeveloper] = useState(game.developer ?? "");
  const [year, setYear] = useState(game.release_year ?? "");
  const [genresText, setGenresText] = useState((game.genres ?? []).join(", "));
  const [uploadingSlot, setUploadingSlot] = useState<null | "cover" | "hero">(null);
  const [dragSlot, setDragSlot] = useState<null | "cover" | "hero">(null);
  const [manualDirty, setManualDirty] = useState(false);
  const coverInputRef = useRef<HTMLInputElement | null>(null);
  const heroInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !saving && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [saving, onClose]);

  const handleImageFile = async (slot: "cover" | "hero", file: File | null | undefined) => {
    if (!file) return;
    setUploadingSlot(slot);
    try {
      const dataUrl = await fileToOptimizedDataUrl(
        file,
        slot === "cover" ? 600 : 1280,
        slot === "cover" ? 900 : 720,
      );
      if (slot === "cover") setCoverUrl(dataUrl);
      else setHeroUrl(dataUrl);
      setManualDirty(true);
      notify(slot === "cover" ? "Capa carregada — clique em Salvar metadados" : "Banner carregado — clique em Salvar metadados");
    } catch (e) {
      notify(e instanceof Error ? e.message : String(e), true);
    } finally {
      setUploadingSlot(null);
    }
  };

  const notifyRef = useRef(notify);
  notifyRef.current = notify;
  const searchSeqRef = useRef(0);

  const runSearch = useCallback(async (term: string) => {
    const q = term.trim();
    if (q.length < 2) return;
    const seq = ++searchSeqRef.current;
    setSearching(true);
    try {
      const items = await api.searchGameMetadata(q);
      if (seq !== searchSeqRef.current) return;
      setResults(items);
      setSearchedOnce(true);
    } catch (e) {
      if (seq !== searchSeqRef.current) return;
      notifyRef.current(String(e), true);
    } finally {
      if (seq === searchSeqRef.current) {
        setSearching(false);
      }
    }
  }, []);

  useEffect(() => {
    runSearch(game.name);
    // Dispara apenas uma vez ao abrir o modal ou trocar de jogo (nunca em re-renders periódicos)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [game.id]);

  const applyCandidate = async (c: MetadataCandidate) => {
    setSaving(true);
    try {
      const meta: GameMetadataInput = {
        cover_url: c.cover_url,
        hero_url: c.hero_url,
        genres: c.genres,
        developer: c.developer,
        release_year: c.release_year,
        source: c.source,
        manual: true,
      };
      const updated = await api.applyGameMetadata(game.id, meta);
      onApplied(updated);
      notify(`Metadados aplicados via ${c.source}`);
      onClose();
    } catch (e) {
      notify(String(e), true);
    } finally {
      setSaving(false);
    }
  };

  const saveManual = async () => {
    setSaving(true);
    try {
      const genres = genresText
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean);
      const meta: GameMetadataInput = {
        cover_url: coverUrl.trim() || null,
        hero_url: heroUrl.trim() || null,
        genres,
        developer: developer.trim() || null,
        release_year: year.trim() || null,
        source: "Manual",
        manual: true,
      };
      const updated = await api.applyGameMetadata(game.id, meta);
      onApplied(updated);
      notify("Metadados salvos");
      onClose();
    } catch (e) {
      notify(String(e), true);
    } finally {
      setSaving(false);
    }
  };

  const coverIsLocal = coverUrl.startsWith("data:");
  const heroIsLocal = heroUrl.startsWith("data:");

  return createPortal(
    <div
      className="modal-bg"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !saving) onClose();
      }}
    >
      <div className="card modal meta-modal">
        <div className="row between" style={{ marginBottom: 2 }}>
          <div>
            <div className="kicker">Metadados · {game.name}</div>
            <h2>Capa, banner e informações</h2>
          </div>
          <button className="btn ghost icon-btn" aria-label="Fechar" title="Fechar (Esc)" disabled={saving} onClick={onClose}>{Ui.close}</button>
        </div>

        <div className="field">
          <label htmlFor="meta-q">Buscar nas fontes ativas (Steam, Xbox, GOG, LaunchBox, SteamGridDB, RAWG)</label>
          <div className="row">
            <input
              id="meta-q"
              className="grow"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && !searching && runSearch(query)}
            />
            <button className="btn primary" style={{ height: 36 }} type="button" disabled={searching || query.trim().length < 2} onClick={() => runSearch(query)}>
              {searching ? "Buscando…" : "Buscar"}
            </button>
          </div>
        </div>

        <div className="meta-results">
          {searching ? (
            <div className="mut sm" style={{ padding: "18px 4px", textAlign: "center" }}>
              Consultando fontes de metadados…
            </div>
          ) : results.length > 0 ? (
            results.map((c, idx) => (
              <div key={`${c.source}:${c.title}:${idx}`} className="meta-cand">
                <div
                  className={`meta-cand-cover ${c.cover_url ? "" : "fallback"}`}
                  style={c.cover_url ? { backgroundImage: cssBgUrl(c.cover_url) } : undefined}
                >
                  {!c.cover_url && <span>{c.title.slice(0, 2).toUpperCase()}</span>}
                </div>
                <div className="grow" style={{ minWidth: 0 }}>
                  <div className="row" style={{ gap: 6, flexWrap: "wrap" }}>
                    <b className="meta-cand-title" title={c.title}>{c.title}</b>
                    <span className="tag auto">{c.source}</span>
                    {c.release_year && <span className="tag year">{c.release_year}</span>}
                  </div>
                  <div className="mut sm" style={{ marginTop: 3, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                    {[c.developer, ...c.genres.slice(0, 2)].filter(Boolean).join(" · ") || "Capa disponível"}
                  </div>
                </div>
                <button className="btn accent sm" disabled={saving} onClick={() => applyCandidate(c)}>
                  Aplicar
                </button>
              </div>
            ))
          ) : searchedOnce ? (
            <div className="mut sm" style={{ padding: "16px 4px", textAlign: "center" }}>
              Nenhum resultado encontrado. Tente encurtar o nome, subir uma foto do computador abaixo ou editar manualmente.
            </div>
          ) : null}
        </div>

        <div className="sep" />

        <div className="meta-upload-section">
          <div className="meta-upload-label">Enviar foto do computador (ou arraste a imagem aqui)</div>
          <div className="meta-upload-grid">
            <div
              className={`meta-upload-tile ${dragSlot === "cover" ? "drag" : ""}`}
              onDragOver={(e) => { e.preventDefault(); setDragSlot("cover"); }}
              onDragLeave={() => setDragSlot((cur) => (cur === "cover" ? null : cur))}
              onDrop={(e) => {
                e.preventDefault();
                setDragSlot(null);
                handleImageFile("cover", e.dataTransfer.files?.[0]);
              }}
            >
              <div
                className="meta-upload-preview cover"
                style={coverUrl ? { backgroundImage: cssBgUrl(coverUrl) } : undefined}
              >
                {!coverUrl && "2:3"}
              </div>
              <div className="meta-upload-info">
                <b>Capa vertical</b>
                <small>
                  {coverIsLocal ? "Foto do PC pronta" : coverUrl ? "Capa atual definida" : "PNG, JPG ou WebP"}
                </small>
                <div className="meta-upload-actions">
                  <button
                    type="button"
                    className="btn accent sm"
                    disabled={saving || uploadingSlot === "cover"}
                    onClick={() => coverInputRef.current?.click()}
                  >
                    {uploadingSlot === "cover" ? "Lendo…" : coverUrl ? "Trocar foto" : "Subir foto"}
                  </button>
                  {coverUrl && (
                    <button
                      type="button"
                      className="btn ghost sm"
                      disabled={saving}
                      title="Remover capa selecionada"
                      aria-label="Remover capa selecionada"
                      onClick={() => { setCoverUrl(""); setManualDirty(true); }}
                    >
                      {Ui.close}
                    </button>
                  )}
                </div>
              </div>
              <input
                ref={coverInputRef}
                type="file"
                accept="image/png,image/jpeg,image/webp,image/gif,image/bmp,image/avif"
                style={{ display: "none" }}
                onChange={(e) => {
                  const f = e.target.files?.[0];
                  e.target.value = "";
                  handleImageFile("cover", f);
                }}
              />
            </div>

            <div
              className={`meta-upload-tile ${dragSlot === "hero" ? "drag" : ""}`}
              onDragOver={(e) => { e.preventDefault(); setDragSlot("hero"); }}
              onDragLeave={() => setDragSlot((cur) => (cur === "hero" ? null : cur))}
              onDrop={(e) => {
                e.preventDefault();
                setDragSlot(null);
                handleImageFile("hero", e.dataTransfer.files?.[0]);
              }}
            >
              <div
                className="meta-upload-preview hero"
                style={heroUrl ? { backgroundImage: cssBgUrl(heroUrl) } : undefined}
              >
                {!heroUrl && "16:9"}
              </div>
              <div className="meta-upload-info">
                <b>Banner de fundo</b>
                <small>
                  {heroIsLocal ? "Foto do PC pronta" : heroUrl ? "Banner atual definido" : "Opcional (usa a capa)"}
                </small>
                <div className="meta-upload-actions">
                  <button
                    type="button"
                    className="btn ghost sm"
                    disabled={saving || uploadingSlot === "hero"}
                    onClick={() => heroInputRef.current?.click()}
                  >
                    {uploadingSlot === "hero" ? "Lendo…" : heroUrl ? "Trocar foto" : "Subir foto"}
                  </button>
                  {heroUrl && (
                    <button
                      type="button"
                      className="btn ghost sm"
                      disabled={saving}
                      title="Remover banner selecionado"
                      aria-label="Remover banner selecionado"
                      onClick={() => { setHeroUrl(""); setManualDirty(true); }}
                    >
                      {Ui.close}
                    </button>
                  )}
                </div>
              </div>
              <input
                ref={heroInputRef}
                type="file"
                accept="image/png,image/jpeg,image/webp,image/gif,image/bmp,image/avif"
                style={{ display: "none" }}
                onChange={(e) => {
                  const f = e.target.files?.[0];
                  e.target.value = "";
                  handleImageFile("hero", f);
                }}
              />
            </div>
          </div>
        </div>

        <div className="row between" style={{ flexWrap: "wrap", gap: 8 }}>
          <button type="button" className="btn link sm" onClick={() => setShowManual((v) => !v)}>
            {showManual ? "Ocultar URLs e detalhes" : "Editar URLs e detalhes"}
            <span className={`chev ${showManual ? "open" : ""}`} style={{ paddingTop: 0 }}>{Ui.chevronDown}</span>
          </button>
          <div className="row" style={{ gap: 8 }}>
            <button className="btn ghost sm" disabled={saving} onClick={onClose}>Fechar</button>
            {(manualDirty || showManual) && (
              <button className="btn primary sm" disabled={saving || uploadingSlot !== null} onClick={saveManual}>
                {saving ? "Salvando…" : "Salvar metadados"}
              </button>
            )}
          </div>
        </div>

        {showManual && (
          <div className="meta-manual-grid">
            <div className="field">
              <label htmlFor="meta-cover">URL da capa (HTTPS){coverIsLocal ? " · foto do PC carregada" : ""}</label>
              <input
                id="meta-cover"
                value={coverIsLocal ? "" : coverUrl}
                onChange={(e) => { setCoverUrl(e.target.value); setManualDirty(true); }}
              />
            </div>
            <div className="field">
              <label htmlFor="meta-hero">URL do banner de fundo (HTTPS){heroIsLocal ? " · foto do PC carregada" : ""}</label>
              <input
                id="meta-hero"
                value={heroIsLocal ? "" : heroUrl}
                onChange={(e) => { setHeroUrl(e.target.value); setManualDirty(true); }}
              />
            </div>
            <div className="grid g2">
              <div className="field">
                <label htmlFor="meta-dev">Estúdio</label>
                <input id="meta-dev" value={developer} onChange={(e) => { setDeveloper(e.target.value); setManualDirty(true); }} />
              </div>
              <div className="field">
                <label htmlFor="meta-year">Ano</label>
                <input id="meta-year" value={year} onChange={(e) => { setYear(e.target.value); setManualDirty(true); }} />
              </div>
            </div>
            <div className="field">
              <label htmlFor="meta-genres">Gêneros (separados por vírgula)</label>
              <input id="meta-genres" value={genresText} onChange={(e) => { setGenresText(e.target.value); setManualDirty(true); }} />
            </div>
          </div>
        )}
      </div>
    </div>,
    document.querySelector(".window") ?? document.body,
  );
}

function GameDetail({ game, appliedProfile, isFav, isHidden, onToggleFav, onToggleHidden, setGames, sessions, diag, theme, cap, setCap, notify, refreshSessions, refreshOptimizedGames, onBack }: {
  game: Game | null; appliedProfile?: OptimizedGameProfile; isFav: boolean; isHidden: boolean; onToggleFav: () => void; onToggleHidden: () => void;
  setGames: (g: Game[]) => void; sessions: Session[]; diag: Diagnosis | null; theme: ThemeId; cap: CaptureStatus | null; setCap: (c: CaptureStatus) => void;
  notify: (m: string, e?: boolean) => void; refreshSessions: () => void; refreshOptimizedGames: () => void; onBack: () => void;
}) {
  const [pickedId, setPickedId] = useState<string | null>(null);
  const [launching, setLaunching] = useState<null | "play" | "measure" | "install">(null);
  const [sharing, setSharing] = useState(false);
  const [showMeta, setShowMeta] = useState(false);
  if (!game) {
    return (
      <div className="empty">
        Jogo não encontrado. <button className="btn link" onClick={onBack}>Voltar</button>
      </div>
    );
  }
  const installed = isGameInstalled(game);
  const pt = fmtPlaytime(game.playtime_mins);
  const ordered = [...sessions].sort((a, b) => b.started_at.localeCompare(a.started_at));
  const active = ordered.find((s) => s.id === pickedId) ?? ordered[0] ?? null;
  const baseline = ordered.length >= 2 ? ordered[ordered.length - 1] : null;
  const compare = active && baseline && active.id !== baseline.id ? baseline : null;
  const live = cap?.active && cap.game_name === game.name;
  const meta = gameMetaLine(game);

  const gpuOnly = active ? isGpuOnly(active.metrics) : false;
  const activeStats = active && !gpuOnly ? gameplayStats(active.metrics) : null;
  const compareStats = compare && !gpuOnly ? gameplayStats(compare.metrics) : null;
  const dAvg = active && compare
    ? (gpuOnly
      ? pctDelta(active.metrics.gpu_busy_pct ?? 0, compare.metrics.gpu_busy_pct ?? 0)
      : pctDelta(activeStats!.avg, compareStats!.avg))
    : null;
  const dLow1 = active && compare && !gpuOnly ? pctDelta(active.metrics.low1_fps, compare.metrics.low1_fps) : null;
  const dCpu = active && compare && gpuOnly && active.metrics.cpu_avg_pct != null && compare.metrics.cpu_avg_pct != null
    ? pctDelta(active.metrics.cpu_avg_pct, compare.metrics.cpu_avg_pct)
    : null;

  const launch = async (measure: boolean) => {
    setLaunching(measure ? "measure" : "play");
    try {
      const res = await api.launchGame(game.id, measure);
      setPickedId(null);
      if (res.started_capture) {
        setCap(await api.captureStatus());
        notify(`Gravando ${res.game_name} — jogue normalmente`);
      } else if (measure) {
        notify(`Abrindo ${res.game_name} — medição e overlay serão ativados automaticamente`);
      } else {
        notify(`Abrindo ${res.game_name} (sem medição)`);
      }
    } catch (e) {
      notify(String(e), true);
    } finally {
      setLaunching(null);
    }
  };
  const install = async () => {
    setLaunching("install");
    try {
      const name = await api.installGame(game.id);
      notify(`Abrindo instalador de ${name} em ${game.launcher}`);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setLaunching(null);
    }
  };
  const stop = async () => {
    try {
      const s = await api.stopCapture();
      setCap(await api.captureStatus());
      if (s) notify(formatSavedSession(s));
      refreshSessions();
    } catch (e) {
      notify(String(e), true);
      setCap(await api.captureStatus());
    }
  };

  const shareCard = async () => {
    if (!active) return;
    setSharing(true);
    try {
      const res = await exportFpsShareCard({ game, session: active, compare, diag, theme });
      notify(
        res.copied
          ? "Card PNG copiado — pressione Ctrl+V para colar"
          : "Card PNG salvo"
      );
    } catch (e) {
      notify(String(e), true);
    } finally {
      setSharing(false);
    }
  };

  const removeCustomGame = async () => {
    if (!confirm(`Remover "${game.name}" da lista?`)) return;
    try {
      setGames(await api.removeCustomGame(game.id));
      notify(`${game.name} removido`);
      onBack();
    } catch (e) {
      notify(String(e), true);
    }
  };

  return (
    <>
      <div className="row between" style={{ marginBottom: 16 }}>
        <button className="btn ghost sm" onClick={onBack}>
          {Ui.arrowLeft}
          Jogos
        </button>
        <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
          <button
            className="btn ghost sm"
            style={isFav ? { color: "var(--yel)", borderColor: "rgba(250, 204, 21, 0.36)" } : undefined}
            onClick={onToggleFav}
            title={isFav ? "Remover dos favoritos" : "Adicionar aos favoritos"}
          >
            {isFav ? Ui.starFillXs : Ui.starXs}
            {isFav ? "Favorito" : "Favoritar"}
          </button>
          <button
            className="btn ghost sm"
            onClick={() => {
              onToggleHidden();
              notify(isHidden ? `${game.name} reexibido na biblioteca` : `${game.name} ocultado da biblioteca`);
            }}
            title={isHidden ? "Mostrar novamente na biblioteca" : "Ocultar este jogo da lista principal"}
          >
            {Ui.eyeOff}
            {isHidden ? "Reexibir" : "Ocultar"}
          </button>
          {active && (
            <button className="btn accent sm" disabled={sharing} onClick={shareCard} title="Gera um card 16:9 pronto para colar no WhatsApp/Discord">
              {sharing ? "Gerando card…" : "Compartilhar card"}
            </button>
          )}
          <button
            className={`btn sm ${!game.cover_url || !game.developer ? "accent" : "ghost"}`}
            onClick={() => setShowMeta(true)}
            title="Buscar e baixar capa, banner, estúdio e gêneros nas fontes do app"
          >
            {!game.cover_url ? "Baixar metadados" : "Metadados"}
          </button>
          {installed && (
            <button className="btn ghost sm" onClick={() => api.openGameFolder(game.id).catch((e) => notify(String(e), true))}>
              Abrir pasta do jogo
            </button>
          )}
          {game.custom && (
            <button className="btn ghost sm" onClick={removeCustomGame} title="Remover jogo adicionado manualmente da biblioteca">
              Remover
            </button>
          )}
        </div>
      </div>

      <div
        className="card gdetail-hero stagger"
        style={{
          ...stagger(0),
          backgroundImage: game.hero_url || game.cover_url
            ? `linear-gradient(105deg, rgba(15, 15, 16, 0.94) 24%, rgba(20, 20, 21, 0.78) 64%, rgba(15, 15, 16, 0.92)), ${cssBgUrl(game.hero_url || game.cover_url || "")}`
            : undefined,
        }}
      >
        <div
          className={`gdetail-cover ${game.cover_url ? "" : "fallback"}`}
          style={game.cover_url ? { backgroundImage: cssBgUrl(game.cover_url) } : undefined}
        >
          {!game.cover_url && <span>{game.name.slice(0, 2).toUpperCase()}</span>}
        </div>
        <div className="grow">
          <div className="row" style={{ gap: 8, marginBottom: 8, flexWrap: "wrap" }}>
            <span className="tag">{game.launcher}</span>
            {!installed && <span className="tag">Não instalado</span>}
            {installed && appliedProfile && (
              <span className="tag applied">
                {Ui.checkXs}
                Otimizado · {presetName(appliedProfile.preset)}
              </span>
            )}
            {game.release_year && <span className="tag year">{game.release_year}</span>}
            {pt && <span className="tag year">{pt} jogados</span>}
            {ordered.length > 0 && (
              <span className="tag">
                {ordered.length} {ordered.length === 1 ? "sessão" : "sessões"}
              </span>
            )}
          </div>
          <h1 style={{ margin: 0 }}>{game.name}</h1>
          {meta && <div className="gdetail-meta">{meta}</div>}
        </div>
        <div className="gdetail-cta">
          {!installed ? (
            <button
              className="btn primary lg"
              disabled={!!launching}
              onClick={install}
              title={`Abre ${game.launcher} para instalar ${game.name}`}
            >
              {Ui.download}
              {launching === "install" ? "Abrindo…" : `Instalar (${game.launcher})`}
            </button>
          ) : live ? (
            <button className="btn danger lg" onClick={stop}>Parar e salvar</button>
          ) : (
            <div className="row" style={{ gap: 8 }}>
              <button
                className="btn lg"
                disabled={!!launching}
                onClick={() => launch(false)}
                title="Abre o jogo sem medição de FPS — o VONRYX minimiza para a bandeja e reabre ao encerrar"
              >
                {Ui.play}
                {launching === "play" ? "Abrindo…" : "Jogar"}
              </button>
              <button
                className="btn primary lg"
                disabled={!!launching || !!cap?.active}
                onClick={() => launch(true)}
                title="Abre o jogo com medição de FPS e overlay — o VONRYX minimiza para a bandeja e reabre ao encerrar"
              >
                {Ui.play}
                {launching === "measure" ? "Abrindo…" : "Jogar e medir"}
              </button>
            </div>
          )}
        </div>
      </div>

      {installed ? (
        <GameOptimizerCard
          game={game}
          appliedProfile={appliedProfile}
          notify={notify}
          refreshOptimizedGames={refreshOptimizedGames}
          refreshSessions={refreshSessions}
        />
      ) : (
        <div className="card uninst-note stagger" style={stagger(1)}>
          <span>
            Jogo encontrado na sua biblioteca <b>{game.launcher}</b>. Instale pelo launcher para liberar a otimização em 1 clique e a medição de FPS.
          </span>
        </div>
      )}

      {!active ? (
        installed ? (
          <div className="empty stagger" style={{ ...stagger(1), marginTop: 18 }}>
            Nenhuma sessão medida para <b>{game.name}</b> ainda. Clique em <b>Jogar e medir</b> para abrir o jogo já com telemetria de FPS.
          </div>
        ) : null
      ) : (
        <>
          {gpuOnly ? (
            <div className="grid gdetail-kpis">
              <div className="card gkpi stagger" style={stagger(1)}>
                <small>Uso de GPU</small>
                <b className="c-cyan">{fmt(active.metrics.gpu_busy_pct ?? 0, 1)}%</b>
                <span>{dAvg !== null ? `${dAvg >= 0 ? "+" : ""}${fmt(dAvg, 1)}% vs. base` : "Aproveitamento da placa"}</span>
              </div>
              <div className="card gkpi stagger" style={stagger(2)}>
                <small>Uso de CPU</small>
                <b>{active.metrics.cpu_avg_pct != null ? `${fmt(active.metrics.cpu_avg_pct, 1)}%` : "—"}</b>
                <span>{dCpu !== null ? `${dCpu >= 0 ? "+" : ""}${fmt(dCpu, 1)}% vs. base` : "Carga total do processador"}</span>
              </div>
              <div className="card gkpi stagger" style={stagger(3)}>
                <small>VRAM máx.</small>
                <b>{active.metrics.vram_max_gb != null ? `${fmt(active.metrics.vram_max_gb, 2)} GB` : "—"}</b>
                <span>Pico de memória de vídeo</span>
              </div>
              <div className="card gkpi stagger" style={stagger(4)}>
                <small>Gargalo</small>
                <b>{active.metrics.bottleneck}</b>
                <span>Diagnóstico da sessão</span>
              </div>
              <div className="card gkpi stagger" style={stagger(5)}>
                <small>Duração</small>
                <b>{fmt(active.metrics.duration_s / 60, 1)} min</b>
                <span>{fmt(active.metrics.frames)} amostras coletadas</span>
              </div>
              <div className="card gkpi stagger" style={stagger(6)}>
                <small>Modo</small>
                <b>Sistema</b>
                <span>Monitoramento seguro anti-cheat</span>
              </div>
            </div>
          ) : (() => {
            const b = activeStats ?? gameplayStats(active.metrics);
            const minCol = b.min < 30 ? "c-red" : b.min < 60 ? "c-yel" : "c-grn";
            return (
              <div className="grid gdetail-kpis fps-grid">
                <div className="card gkpi stagger" style={stagger(1)}>
                  <small>FPS médio in-game</small>
                  <b className="c-cyan">{fmt(b.avg, 1)}</b>
                  <span>
                    {dAvg !== null
                      ? `${dAvg >= 0 ? "+" : ""}${fmt(dAvg, 1)}% vs. base${b.trimmed ? " · sem menus" : ""}`
                      : b.trimmed
                        ? `Sem telas de loading · ${fmt(active.metrics.frames)} frames`
                        : `${fmt(active.metrics.frames)} frames`}
                  </span>
                </div>
                <div className="card gkpi stagger" style={stagger(2)}>
                  <small>FPS mínimo in-game</small>
                  <b className={minCol}>{fmt(b.min, 1)}</b>
                  <span>Menor 1s em gameplay</span>
                </div>
                <div className="card gkpi stagger" style={stagger(3)}>
                  <small>FPS máximo in-game</small>
                  <b className="c-grn">{fmt(b.max, 1)}</b>
                  <span>{b.trimmed ? "Pico real (menus filtrados)" : "Pico sustentado (1s)"}</span>
                </div>
                <div className="card gkpi stagger" style={stagger(4)}>
                  <small>1% Low</small>
                  <b>{fmt(active.metrics.low1_fps, 1)}</b>
                  <span>{dLow1 !== null ? `${dLow1 >= 0 ? "+" : ""}${fmt(dLow1, 1)}% vs. base` : "Fluidez nas quedas"}</span>
                </div>
                <div className="card gkpi stagger" style={stagger(5)}>
                  <small>0,1% Low</small>
                  <b>{fmt(active.metrics.low01_fps, 1)}</b>
                  <span>Quedas pontuais</span>
                </div>
                <div className="card gkpi stagger" style={stagger(6)}>
                  <small>Frametime</small>
                  <b>{fmt(active.metrics.avg_frametime_ms, 2)} ms</b>
                  <span>P99: {fmt(active.metrics.p99_frametime_ms, 2)} ms</span>
                </div>
                <div className="card gkpi stagger" style={stagger(7)}>
                  <small>Stutters</small>
                  <b className={active.metrics.stutters > 30 ? "c-red" : "c-grn"}>{fmt(active.metrics.stutters)}</b>
                  <span>{fmt(active.metrics.duration_s / 60, 1)} min de sessão</span>
                </div>
                <div className="card gkpi stagger" style={stagger(8)}>
                  <small>Gargalo</small>
                  <b>{active.metrics.bottleneck}</b>
                  <span>
                    {[
                      active.metrics.gpu_busy_pct != null ? `GPU ${fmt(active.metrics.gpu_busy_pct, 0)}%` : null,
                      active.metrics.cpu_avg_pct != null ? `CPU ${fmt(active.metrics.cpu_avg_pct, 0)}%` : null,
                      active.metrics.vram_max_gb != null ? `VRAM ${fmt(active.metrics.vram_max_gb, 1)} GB` : null,
                    ].filter(Boolean).join(" · ") || "Análise de frame"}
                  </span>
                </div>
              </div>
            );
          })()}

          <TelemetryChart primary={active} baseline={compare} />

          <section className="sec">
            <h3>Histórico de sessões ({ordered.length})</h3>
            <div className="grid">
              {ordered.map((s, idx) => (
                <div
                  key={s.id}
                  className={`card sess-item clickable stagger ${s.id === active.id ? "selected" : ""}`}
                  style={stagger(idx + 5)}
                  onClick={() => setPickedId(s.id)}
                >
                  <div className="grow">
                    <div className="row" style={{ gap: 8 }}>
                      <b>{s.label || "Sessão medida"}</b>
                      <span className="mut sm">· {new Date(s.started_at).toLocaleString("pt-BR")} · {fmt(s.metrics.duration_s / 60, 1)} min</span>
                    </div>
                    <div className="mut sm" style={{ marginTop: 3 }}>
                      {isGpuOnly(s.metrics) ? (
                        <>
                          <b className="c-cyan">GPU {fmt(s.metrics.gpu_busy_pct ?? 0, 1)}%</b>
                          {s.metrics.cpu_avg_pct != null && <> · CPU <b>{fmt(s.metrics.cpu_avg_pct, 1)}%</b></>}
                          {s.metrics.vram_max_gb != null && <> · VRAM <b>{fmt(s.metrics.vram_max_gb, 2)} GB</b></>}
                          {" · "}gargalo {s.metrics.bottleneck}
                        </>
                      ) : (() => {
                        const b = gameplayStats(s.metrics);
                        return (
                          <>
                            <b className="c-cyan">{fmt(b.avg, 1)} FPS</b> · mín <b>{fmt(b.min, 1)}</b> · máx <b>{fmt(b.max, 1)}</b> · 1% low <b>{fmt(s.metrics.low1_fps, 1)}</b> · {s.metrics.stutters} stutters · gargalo {s.metrics.bottleneck}
                          </>
                        );
                      })()}
                    </div>
                  </div>
                  <div className="row" onClick={(e) => e.stopPropagation()}>
                    <button
                      className="btn ghost icon-btn"
                      title="Apagar sessão"
                      aria-label="Apagar sessão"
                      onClick={() => confirm("Apagar esta sessão?") && api.deleteSession(s.id).then(refreshSessions)}
                    >
                      {Ui.close}
                    </button>
                  </div>
                </div>
              ))}
            </div>
          </section>
        </>
      )}

      {showMeta && (
        <GameMetadataModal
          game={game}
          onClose={() => setShowMeta(false)}
          onApplied={setGames}
          notify={notify}
        />
      )}
    </>
  );
}

function Spark({ data, color = "var(--cyan)" }: { data: number[]; color?: string }) {
  if (data.length < 2) return null;
  const W = 600, H = 76, P = 4, max = Math.max(...data) * 1.1;
  const pts = data.map((v, i) => [((i / (data.length - 1)) * W).toFixed(1), (H - P - (v / max) * (H - 2 * P)).toFixed(1)]);
  const line = pts.map(([x, y], i) => `${i ? "L" : "M"}${x},${y}`).join("");
  const area = `${line} L${W},${H} L0,${H} Z`;
  return (
    <svg className="spark" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none">
      <defs>
        <linearGradient id="sg" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={color} stopOpacity="0.18" />
          <stop offset="100%" stopColor={color} stopOpacity="0" />
        </linearGradient>
      </defs>
      <path d={area} fill="url(#sg)" />
      <path d={line} fill="none" stroke={color} strokeWidth="2" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}

function Sessoes({ sessions, refresh }: { sessions: Session[]; refresh: () => void }) {
  return (
    <>
      <div className="page-head">
        <div>
          <div className="kicker">Sessões</div>
          <h1>{sessions.length ? "Resultados medidos" : "Nenhuma sessão ainda"}</h1>
          <p className="page-sub">
            {sessions.length
              ? "Histórico de capturas e evolução de desempenho nos seus jogos"
              : "Abra um jogo com o VONRYX rodando e jogue alguns minutos. Os resultados aparecem aqui."}
          </p>
        </div>
      </div>

      {!sessions.length ? (
        <div className="empty stagger" style={stagger(0)}>Nenhuma captura registrada até o momento</div>
      ) : (
        <div className="grid">
          {sessions.map((s, idx) => (
            <div key={s.id} className="card sess stagger" style={stagger(idx)}>
              <div className="row between">
                <div>
                  <b className="sess-name">{s.game_name}</b>
                  {s.label && <span className="mut sm"> · {s.label}</span>}
                  <span className="mut sm"> · {new Date(s.started_at).toLocaleString("pt-BR")} · {fmt(s.metrics.duration_s / 60, 1)} min</span>
                </div>
                <div className="row">
                  <button
                    className="btn ghost icon-btn"
                    title="Apagar sessão"
                    aria-label="Apagar sessão"
                    onClick={() => confirm("Apagar esta sessão?") && api.deleteSession(s.id).then(refresh)}
                  >
                    {Ui.close}
                  </button>
                </div>
              </div>
              {isGpuOnly(s.metrics) ? (
                <div className="stats gpu5">
                  <div><small>Uso de GPU</small><b>{fmt(s.metrics.gpu_busy_pct ?? 0, 1)}%</b></div>
                  <div><small>Uso de CPU</small><b>{s.metrics.cpu_avg_pct != null ? `${fmt(s.metrics.cpu_avg_pct, 1)}%` : "—"}</b></div>
                  <div><small>VRAM máx.</small><b>{s.metrics.vram_max_gb != null ? `${fmt(s.metrics.vram_max_gb, 2)} GB` : "—"}</b></div>
                  <div><small>Amostras</small><b>{fmt(s.metrics.frames)}</b></div>
                  <div><small>Gargalo</small><b>{s.metrics.bottleneck}</b></div>
                </div>
              ) : (() => {
                const b = gameplayStats(s.metrics);
                return (
                  <div className="stats">
                    <div><small>FPS in-game</small><b className="c-cyan">{fmt(b.avg, 1)}</b></div>
                    <div><small>Mín / Máx</small><b>{fmt(b.min, 0)} / {fmt(b.max, 0)}</b></div>
                    <div><small>1% low</small><b>{fmt(s.metrics.low1_fps, 1)}</b></div>
                    <div><small>0,1% low</small><b>{fmt(s.metrics.low01_fps, 1)}</b></div>
                    <div><small>Stutters</small><b>{s.metrics.stutters}</b></div>
                    <div><small>Gargalo</small><b>{s.metrics.bottleneck}</b></div>
                  </div>
                );
              })()}
              <Spark data={s.metrics.timeline} />
            </div>
          ))}
        </div>
      )}
    </>
  );
}

const STORE_INTEGRATIONS: { key: keyof LibraryIntegrationsConfig; label: string; matchers: string[] }[] = [
  { key: "steam", label: "Steam", matchers: ["steam"] },
  { key: "epic", label: "Epic Games", matchers: ["epic games"] },
  { key: "gog", label: "GOG", matchers: ["gog"] },
  { key: "ea", label: "EA app", matchers: ["ea app"] },
  { key: "ubisoft", label: "Ubisoft Connect", matchers: ["ubisoft connect"] },
  { key: "xbox", label: "Xbox / MS Store", matchers: ["xbox"] },
  { key: "battlenet", label: "Battle.net", matchers: ["battle.net"] },
  { key: "riot", label: "Riot Games", matchers: ["riot games"] },
  { key: "amazon", label: "Amazon Games", matchers: ["amazon games"] },
  { key: "itch", label: "itch.io", matchers: ["itch.io"] },
  { key: "rockstar", label: "Rockstar", matchers: ["rockstar"] },
  { key: "minecraft", label: "Minecraft", matchers: ["sklauncher", "prism launcher", "modrinth", "tlauncher", "minecraft"] },
  {
    key: "emulators",
    label: "Emuladores e locais",
    matchers: [
      "portátil",
      "ps2 (pcsx2)",
      "ps3 (rpcs3)",
      "ps4 (shadps4)",
      "wii u (cemu)",
      "gc/wii (dolphin)",
      "psp (ppsspp)",
      "ps1 (duckstation)",
      "xbox 360 (xenia)",
      "switch (eden)",
      "switch (yuzu)",
      "switch (citron)",
      "switch (sudachi)",
      "switch (ryujinx)",
      "switch (emulador)",
    ],
  },
];

function Ajustes({
  cfg,
  setCfg,
  save,
  games,
  setGames,
  notify,
  upd,
  cap,
  installingUpd,
  onCheckUpdates,
  onInstallUpdate,
  onToggleUpdateOnGameExit,
}: {
  cfg: Config;
  setCfg: (c: Config) => void;
  save: (c: Config) => Promise<void>;
  games: Game[];
  setGames: (g: Game[]) => void;
  notify: (m: string, e?: boolean) => void;
  upd: UpdateStatus | null;
  cap: CaptureStatus | null;
  installingUpd: boolean;
  onCheckUpdates: () => Promise<void>;
  onInstallUpdate: () => Promise<void>;
  onToggleUpdateOnGameExit: (enabled: boolean) => Promise<void>;
}) {
  const [autostart, setAutostart] = useState(false);
  const [autoBusy, setAutoBusy] = useState(false);
  const [showSupport, setShowSupport] = useState(false);
  const [metaBusy, setMetaBusy] = useState(false);
  const [syncBusy, setSyncBusy] = useState(false);
  const [autoSteamId, setAutoSteamId] = useState<string | null>(null);
  const [playniteDetected, setPlayniteDetected] = useState(false);
  const [connectors, setConnectors] = useState<StoreConnectorStatus[]>([]);
  const [connBusy, setConnBusy] = useState<string | null>(null);
  const ov: OverlayConfig = { ...DEFAULT_OVERLAY, ...cfg.overlay };
  const metaSrc: MetadataSourcesConfig = { ...DEFAULT_METADATA_SOURCES, ...cfg.metadata_sources };
  const libInt: LibraryIntegrationsConfig = { ...DEFAULT_LIBRARY_INTEGRATIONS, ...cfg.library_integrations };

  const reloadConnectors = useCallback(() => {
    api.listStoreConnectors().then(setConnectors).catch(() => {});
  }, []);

  useEffect(() => {
    api
      .detectLibrarySources()
      .then((src) => {
        setAutoSteamId(src.steam_id);
        setPlayniteDetected(src.playnite_installed);
      })
      .catch(() => {
        api.detectSteamAccount().then(setAutoSteamId).catch(() => {});
      });
    reloadConnectors();
  }, [reloadConnectors]);

  useEffect(() => {
    let alive = true;
    const unsubs: Array<() => void> = [];
    listen<StoreConnectorEvent>("store-connector-updated", (e) => {
      if (!alive) return;
      const ev = e.payload;
      setConnBusy((cur) => (cur === ev.store ? null : cur));
      reloadConnectors();
      api.getConfig().then(setCfg).catch(() => {});
      notify(ev.message, !ev.ok);
    }).then((fn) => {
      if (alive) unsubs.push(fn);
      else fn();
    });
    listen("store-auth-closed", () => {
      if (!alive) return;
      setConnBusy(null);
    }).then((fn) => {
      if (alive) unsubs.push(fn);
      else fn();
    });
    return () => {
      alive = false;
      unsubs.forEach((fn) => fn());
    };
  }, [notify, reloadConnectors, setCfg]);

  const handleConnectStore = async (storeId: string, forceLogin = false) => {
    setConnBusy(storeId);
    try {
      await api.connectStoreAccount(storeId, forceLogin);
    } catch (e) {
      setConnBusy(null);
      notify(String(e), true);
    }
  };

  const handleDisconnectStore = async (storeId: string, label: string) => {
    setConnBusy(storeId);
    try {
      const updated = await api.disconnectStoreAccount(storeId);
      setGames(updated);
      reloadConnectors();
      api.getConfig().then(setCfg).catch(() => {});
      notify(`Conta ${label} desconectada`);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setConnBusy(null);
    }
  };

  const storeStats = useMemo(() => {
    const map: Record<string, { inst: number; uninst: number }> = {};
    for (const s of STORE_INTEGRATIONS) map[s.key] = { inst: 0, uninst: 0 };
    for (const g of games) {
      const low = g.launcher.toLowerCase();
      const found = STORE_INTEGRATIONS.find((s) => s.matchers.includes(low));
      if (!found) continue;
      if (isGameInstalled(g)) map[found.key].inst++;
      else map[found.key].uninst++;
    }
    return map;
  }, [games]);

  const runLibrarySync = async (nextCfg?: Config) => {
    setSyncBusy(true);
    try {
      if (nextCfg) await save(nextCfg);
      const updated = await api.syncLibraries();
      setGames(updated);
      const inst = updated.filter((g) => isGameInstalled(g)).length;
      notify(`Bibliotecas sincronizadas · ${inst} instalados · ${updated.length - inst} na conta`);
    } catch (e) {
      notify(String(e), true);
    } finally {
      setSyncBusy(false);
    }
  };

  const updateLibInt = (patch: Partial<LibraryIntegrationsConfig>, resync = true) => {
    const next: Config = { ...cfg, library_integrations: { ...libInt, ...patch } };
    if (resync) {
      runLibrarySync(next);
    } else {
      setCfg(next);
    }
  };

  const updateMetaSources = (patch: Partial<MetadataSourcesConfig>, persist = true) => {
    const next: Config = { ...cfg, metadata_sources: { ...metaSrc, ...patch } };
    if (persist) {
      save(next);
    } else {
      setCfg(next);
    }
  };

  const runMetadataRefresh = async () => {
    setMetaBusy(true);
    try {
      const res = await api.refreshMetadata(false);
      setGames(res.games);
      notify(
        res.updated > 0
          ? `${res.updated} ${res.updated === 1 ? "jogo atualizado" : "jogos atualizados"} com novos dados${res.missing > 0 ? ` · ${res.missing} ainda sem capa` : ""}`
          : res.missing > 0
            ? `Nenhuma capa nova encontrada automaticamente (${res.missing} sem capa — você pode editar direto na tela do jogo)`
            : "Todos os jogos já estão com capa, banner e informações completas",
      );
    } catch (e) {
      notify(String(e), true);
    } finally {
      setMetaBusy(false);
    }
  };

  useEffect(() => {
    api.getAutostart().then(setAutostart);
  }, []);

  const updateOverlay = (patch: Partial<OverlayConfig>) => {
    const next: Config = { ...cfg, overlay: { ...ov, ...patch } };
    save(next);
  };

  const toggleAutostart = async (enabled: boolean) => {
    setAutoBusy(true);
    try {
      setAutostart(await api.setAutostart(enabled));
      notify(enabled ? "VONRYX vai iniciar com o Windows (em segundo plano)" : "Inicialização automática desativada");
    } catch (e) {
      notify(String(e), true);
    } finally {
      setAutoBusy(false);
    }
  };
  return (
    <>
      <div className="page-head">
        <div>
          <div className="kicker">Ajustes</div>
          <h1>Preferências</h1>
          <p className="page-sub">Integrações de bibliotecas, overlay em jogo, metadados e comportamento em segundo plano</p>
        </div>
      </div>

      <div className="card form ov-settings stagger" style={stagger(0)}>
        <div className="row between" style={{ gap: 12 }}>
          <div>
            <div className="kicker" style={{ marginBottom: 4 }}>Bibliotecas</div>
            <h2 className="ov-sec-title">Integrações de jogos</h2>
          </div>
          <button
            type="button"
            className="btn primary sm"
            disabled={syncBusy}
            onClick={() => runLibrarySync()}
            title="Sincroniza jogos instalados e não instalados de todas as lojas ativas"
          >
            <span className={syncBusy ? "spin" : ""} style={{ display: "inline-flex" }}>{Ui.refresh}</span>
            {syncBusy ? "Sincronizando…" : "Sincronizar"}
          </button>
        </div>

        <label className="switch-row">
          <div>
            <b>Importar jogos não instalados</b>
            <small>Lê automaticamente os catálogos locais das lojas instaladas neste PC (Steam, Epic, GOG, EA, Ubisoft, Battle.net, Amazon e itch.io) sem exigir login</small>
          </div>
          <input
            className="switch"
            type="checkbox"
            checked={libInt.import_uninstalled}
            disabled={syncBusy}
            onChange={(e) => updateLibInt({ import_uninstalled: e.target.checked })}
          />
        </label>

        {libInt.import_uninstalled && playniteDetected && (
          <label className="switch-row">
            <div>
              <b>Complementar com catálogo do Playnite</b>
              <small>Playnite detectado neste PC · importa jogos extras, gêneros e tempo jogado já organizados lá</small>
            </div>
            <input
              className="switch"
              type="checkbox"
              checked={libInt.sync_playnite}
              disabled={syncBusy}
              onChange={(e) => updateLibInt({ sync_playnite: e.target.checked })}
            />
          </label>
        )}

        <div className="field">
          <label>Lojas e launchers ativos</label>
          <div className="lib-int-grid">
            {STORE_INTEGRATIONS.map((s) => {
              const on = Boolean(libInt[s.key]);
              const st = storeStats[s.key] || { inst: 0, uninst: 0 };
              const sub =
                st.inst > 0 && st.uninst > 0
                  ? `${st.inst} inst. · ${st.uninst} conta`
                  : st.inst > 0
                    ? `${st.inst} ${st.inst === 1 ? "instalado" : "instalados"}`
                    : st.uninst > 0
                      ? `${st.uninst} na conta`
                      : "Sem jogos";
              return (
                <button
                  key={s.key}
                  type="button"
                  disabled={syncBusy}
                  className={`lib-int-card ${on ? "on" : ""}`}
                  onClick={() => updateLibInt({ [s.key]: !on })}
                >
                  <div className="lib-int-info">
                    <b>{s.label}</b>
                    <small>{sub}</small>
                  </div>
                  <span className="lib-int-dot" />
                </button>
              );
            })}
          </div>
        </div>

        {libInt.import_uninstalled && connectors.length > 0 && (
          <>
            <div className="sep" />
            <div className="field">
              <div className="row between" style={{ gap: 12 }}>
                <div>
                  <label style={{ marginBottom: 0 }}>Contas conectadas (opcional)</label>
                  <small className="mut" style={{ display: "block", marginTop: 2 }}>
                    Conecte diretamente pelo login oficial de cada loja para ver 100% dos seus jogos não instalados sem precisar de Playnite ou GOG Galaxy. Nenhuma senha é salva — apenas o catálogo local.
                  </small>
                </div>
              </div>
              <div className="store-conn-grid">
                {connectors.map((c) => {
                  const busy = connBusy === c.store;
                  const syncDate = c.synced_at
                    ? new Date(c.synced_at).toLocaleDateString("pt-BR", { day: "2-digit", month: "2-digit" })
                    : null;
                  const sub = c.connected
                    ? [
                        c.account_name || "Conta conectada",
                        c.game_count > 0 ? `${fmt(c.game_count)} jogos` : null,
                        syncDate ? `sync ${syncDate}` : null,
                      ]
                        .filter(Boolean)
                        .join(" · ")
                    : c.store === "xbox"
                      ? "Conecte para importar PC e Game Pass"
                      : "Leitura local ativa · conecte para catálogo completo";
                  return (
                    <div key={c.store} className={`store-conn-card ${c.connected ? "on" : ""}`}>
                      <div className="store-conn-meta">
                        <div className="store-conn-head">
                          <span className="store-conn-dot" />
                          <b>{c.label}</b>
                        </div>
                        <small title={sub}>{sub}</small>
                      </div>
                      <div className="store-conn-actions">
                        <button
                          type="button"
                          className="btn ghost sm"
                          disabled={syncBusy || connBusy !== null}
                          onClick={() => handleConnectStore(c.store, false)}
                          title={c.connected ? "Atualizar catálogo desta conta" : `Abrir login oficial ${c.label}`}
                        >
                          {busy ? (
                            <>
                              <span className="spin" style={{ display: "inline-flex" }}>{Ui.refresh}</span>
                              {c.connected ? "Atualizando…" : "Conectando…"}
                            </>
                          ) : c.connected ? (
                            "Atualizar"
                          ) : (
                            "Conectar"
                          )}
                        </button>
                        {c.connected && (
                          <button
                            type="button"
                            className="btn ghost icon-btn"
                            disabled={syncBusy || connBusy !== null}
                            title={`Desconectar ${c.label}`}
                            aria-label={`Desconectar ${c.label}`}
                            onClick={() => handleDisconnectStore(c.store, c.label)}
                          >
                            {Ui.close}
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          </>
        )}

        <div className="sep" />

        <div className="field">
          <div className="row between" style={{ gap: 12 }}>
            <div>
              <label style={{ marginBottom: 0 }}>Pastas extras de jogos e emuladores</label>
              <small className="mut" style={{ display: "block", marginTop: 2 }}>
                PCSX2 (PS2), RPCS3 (PS3), shadPS4 (PS4), Cemu (Wii U), Switch, jogos portáteis e pastas padrão já são detectados automaticamente
              </small>
            </div>
            <button
              type="button"
              className="btn ghost sm"
              disabled={syncBusy}
              onClick={async () => {
                try {
                  const picked = await api.pickFolder();
                  if (!picked) return;
                  const cur = libInt.custom_scan_dirs || [];
                  if (cur.some((d) => d.toLowerCase() === picked.toLowerCase())) {
                    notify("Esta pasta já está na lista de varredura");
                    return;
                  }
                  updateLibInt({ custom_scan_dirs: [...cur, picked] });
                } catch (e) {
                  notify(String(e), true);
                }
              }}
            >
              {Ui.plus}
              Adicionar pasta
            </button>
          </div>

          {(libInt.custom_scan_dirs || []).length > 0 && (
            <div className="scan-dirs-list">
              {(libInt.custom_scan_dirs || []).map((dir) => (
                <div key={dir} className="scan-dir-row">
                  <span className="mono" title={dir}>{dir}</span>
                  <button
                    type="button"
                    className="btn ghost icon-btn"
                    disabled={syncBusy}
                    title="Remover pasta"
                    aria-label="Remover pasta"
                    onClick={() =>
                      updateLibInt({
                        custom_scan_dirs: (libInt.custom_scan_dirs || []).filter((d) => d !== dir),
                      })
                    }
                  >
                    {Ui.close}
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>

        <div className="sep" />

        <div className="grid g2">
          <div className="field">
            <label htmlFor="steam-id">SteamID64 (opcional)</label>
            <input
              id="steam-id"
              placeholder={autoSteamId ? `Detectado: ${autoSteamId}` : "7656119..."}
              value={libInt.steam_id}
              onChange={(e) => updateLibInt({ steam_id: e.target.value }, false)}
              onBlur={() => save({ ...cfg, library_integrations: libInt })}
            />
            <small className="mut">
              {autoSteamId
                ? `Conta local detectada automaticamente (${autoSteamId})`
                : "Usado na sincronização da conta Steam quando o perfil é público ou com chave API"}
            </small>
          </div>

          <div className="field">
            <label htmlFor="steam-key">Chave Steam Web API (opcional)</label>
            <input
              id="steam-key"
              type="password"
              value={libInt.steam_api_key}
              onChange={(e) => updateLibInt({ steam_api_key: e.target.value }, false)}
              onBlur={() => save({ ...cfg, library_integrations: libInt })}
            />
            <small className="mut">Sincroniza 100% da biblioteca Steam mesmo se seus detalhes de jogos forem privados</small>
          </div>
        </div>
      </div>

      <div className="card form ov-settings stagger" style={{ ...stagger(1), marginTop: 16 }}>
        <div className="row between">
          <div>
            <div className="kicker" style={{ marginBottom: 4 }}>Overlay em jogo</div>
            <h2 className="ov-sec-title">Telemetria na tela</h2>
          </div>
          <button
            type="button"
            className={`btn sm ${ov.enabled ? "accent" : "ghost"}`}
            onClick={() => updateOverlay({ enabled: !ov.enabled })}
          >
            {ov.enabled ? (
              <>
                {Ui.checkXs}
                Overlay ativo
              </>
            ) : (
              "Overlay desativado"
            )}
          </button>
        </div>

        <label className="switch-row">
          <div>
            <b>Ativar overlay em jogo</b>
            <small>
              Ligue ou desligue aqui ou direto no jogo com <kbd>Alt+Shift+O</kbd> e troque o estilo com <kbd>Alt+Shift+P</kbd>
            </small>
          </div>
          <input
            className="switch"
            type="checkbox"
            checked={ov.enabled}
            onChange={(e) => updateOverlay({ enabled: e.target.checked })}
          />
        </label>

        <div className="field">
          <label>Estilo do overlay</label>
          <div className="ov-style-grid">
            {OVERLAY_STYLES.map((s) => (
              <button
                key={s.id}
                type="button"
                className={`ov-style-card ${ov.style === s.id ? "on" : ""}`}
                onClick={() => updateOverlay({ style: s.id })}
              >
                <div className="ov-sc-top">
                  <span>{s.id}</span>
                  <em>{s.tag}</em>
                </div>
                <b>{s.name}</b>
                <small>{s.desc}</small>
              </button>
            ))}
          </div>
        </div>

        <div className="ov-controls-row">
          <div className="field grow">
            <label>Posição na tela</label>
            <div className="ov-pos-row">
              {OVERLAY_POSITIONS.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  className={`btn sm ${ov.position === p.id ? "accent" : "ghost"}`}
                  onClick={() => updateOverlay({ position: p.id })}
                >
                  {Ui.corner(p.id)}
                  {p.label}
                </button>
              ))}
            </div>
          </div>

          <div className="field ov-opacity-field">
            <label htmlFor="ov-op">Opacidade ({ov.opacity}%)</label>
            <input
              id="ov-op"
              type="range"
              min={45}
              max={100}
              value={ov.opacity}
              onChange={(e) => updateOverlay({ opacity: Number(e.target.value) })}
            />
          </div>

          <div className="field ov-opacity-field">
            <label htmlFor="ov-scale">Tamanho ({ov.scale ?? 100}%)</label>
            <input
              id="ov-scale"
              type="range"
              min={80}
              max={130}
              step={5}
              value={ov.scale ?? 100}
              onChange={(e) => updateOverlay({ scale: Number(e.target.value) })}
            />
          </div>
        </div>

        <div className="field">
          <label>Métricas exibidas no overlay</label>
          <div className="ov-metric-chips">
            {(
              [
                ["show_gpu_details", "GPU Temp / Clock / W"],
                ["show_cpu_details", "CPU Temp / Clock"],
                ["show_ram", "VRAM & RAM"],
                ["show_frametime_graph", "Gráfico Frametime"],
                ["show_api", "API Gráfica (DX12/VK)"],
              ] as const
            ).map(([key, lbl]) => {
              const on = ov[key] ?? true;
              return (
                <button
                  key={key}
                  type="button"
                  className={`ov-chip-btn ${on ? "on" : ""}`}
                  onClick={() => updateOverlay({ [key]: !on })}
                >
                  <i />
                  {lbl}
                </button>
              );
            })}
          </div>
        </div>
      </div>

      <div className="card form stagger" style={{ ...stagger(1), marginTop: 16 }}>
        <div className="field">
          <label htmlFor="uname">Seu nome na página personalizada</label>
          <input
            id="uname"
            value={cfg.user_name}
            onChange={(e) => setCfg({ ...cfg, user_name: e.target.value })}
            onBlur={() => save(cfg)}
          />
        </div>

        <div className="sep" />

        <label className="switch-row">
          <div>
            <b>Animações da interface</b>
            <small>Transições suaves entre abas, lista/cards e janelas. Desative para modo instantâneo.</small>
          </div>
          <input
            className="switch"
            type="checkbox"
            checked={cfg.animations ?? true}
            onChange={(e) => save({ ...cfg, animations: e.target.checked })}
          />
        </label>

        <label className="switch-row">
          <div>
            <b>Iniciar com o Windows</b>
            <small>Abre discretamente na bandeja ao ligar o PC (gerenciável no Gerenciador de Tarefas)</small>
          </div>
          <input className="switch" type="checkbox" checked={autostart} disabled={autoBusy} onChange={(e) => toggleAutostart(e.target.checked)} />
        </label>

        <label className="switch-row">
          <div>
            <b>Medir jogos automaticamente</b>
            <small>Detecta quando um jogo abre e grava os frames em segundo plano</small>
          </div>
          <input className="switch" type="checkbox" checked={cfg.auto_monitor} onChange={(e) => save({ ...cfg, auto_monitor: e.target.checked })} />
        </label>

        <div className="sep" />

        <div className="row between" style={{ flexWrap: "wrap", gap: 12 }}>
          <p className="mut sm">Fechar a janela mantém o VONRYX na bandeja. Para encerrar, clique direito no ícone e escolha Sair.</p>
          <button
            type="button"
            className="btn link sm"
            onClick={() => setShowSupport((v) => !v)}
          >
            {showSupport ? "Ocultar suporte" : "Suporte"}
            <span className={`chev ${showSupport ? "open" : ""}`} style={{ paddingTop: 0 }}>{Ui.chevronDown}</span>
          </button>
        </div>

        {showSupport && (
          <div className="row" style={{ gap: 8, flexWrap: "wrap", marginTop: 8 }}>
            <button
              className="btn ghost sm"
              onClick={async () => {
                try {
                  const text = await api.getRecentLogs(150);
                  await navigator.clipboard?.writeText(text);
                  notify("Relatório de suporte copiado — pressione Ctrl+V para colar");
                } catch (e) {
                  notify(String(e), true);
                }
              }}
            >
              Copiar diagnóstico de suporte
            </button>
            <button className="btn ghost sm" onClick={() => api.openLogsFolder()}>Abrir pasta de suporte</button>
            <button className="btn ghost sm" onClick={() => api.openDataFolder()}>Abrir pasta de dados</button>
          </div>
        )}
      </div>

      <div className="card form ov-settings stagger" style={{ ...stagger(2), marginTop: 16 }}>
        <div className="row between" style={{ gap: 12 }}>
          <div>
            <div className="kicker" style={{ marginBottom: 4 }}>Metadados</div>
            <h2 className="ov-sec-title">Fontes de metadados</h2>
          </div>
          <button
            className="btn primary sm"
            disabled={metaBusy}
            onClick={runMetadataRefresh}
            title="Busca capa, banner, estúdio e gêneros apenas para os jogos que ainda não têm"
          >
            <span className={metaBusy ? "spin" : ""} style={{ display: "inline-flex" }}>{Ui.refresh}</span>
            {metaBusy ? "Atualizando…" : "Atualizar"}
          </button>
        </div>

        <label className="switch-row">
          <div>
            <b>Steam Store</b>
            <small>Capas verticais oficiais, banners hero, estúdio, gêneros e ano em português</small>
          </div>
          <input
            className="switch"
            type="checkbox"
            checked={metaSrc.steam}
            onChange={(e) => updateMetaSources({ steam: e.target.checked })}
          />
        </label>

        <label className="switch-row">
          <div>
            <b>Xbox / Microsoft Store</b>
            <small>Cobre jogos do Xbox, Game Pass, Roblox, Asphalt, Minecraft e títulos fora da Steam</small>
          </div>
          <input
            className="switch"
            type="checkbox"
            checked={metaSrc.xbox}
            onChange={(e) => updateMetaSources({ xbox: e.target.checked })}
          />
        </label>

        <label className="switch-row">
          <div>
            <b>GOG Catalog</b>
            <small>Capas e metadados de clássicos e jogos DRM-free</small>
          </div>
          <input
            className="switch"
            type="checkbox"
            checked={metaSrc.gog}
            onChange={(e) => updateMetaSources({ gog: e.target.checked })}
          />
        </label>

        <label className="switch-row">
          <div>
            <b>LaunchBox GamesDB</b>
            <small>Catálogo completo de PC, consoles e emuladores com capas HD e banners</small>
          </div>
          <input
            className="switch"
            type="checkbox"
            checked={metaSrc.launchbox}
            onChange={(e) => updateMetaSources({ launchbox: e.target.checked })}
          />
        </label>

        <label className="switch-row">
          <div>
            <b>CheapShark (busca cruzada)</b>
            <small>Localiza correspondências entre lojas quando o nome do jogo varia</small>
          </div>
          <input
            className="switch"
            type="checkbox"
            checked={metaSrc.cheapshark}
            onChange={(e) => updateMetaSources({ cheapshark: e.target.checked })}
          />
        </label>

        <div className="sep" />

        <div className="grid g2">
          <div className="field">
            <label htmlFor="sgdb-key">Chave API SteamGridDB (opcional)</label>
            <input
              id="sgdb-key"
              type="password"
              value={metaSrc.steamgriddb_key}
              onChange={(e) => updateMetaSources({ steamgriddb_key: e.target.value }, false)}
              onBlur={() => save({ ...cfg, metadata_sources: metaSrc })}
            />
            <small className="mut">Capas 600×900 e banners da comunidade em qualquer jogo ou emulador</small>
          </div>

          <div className="field">
            <label htmlFor="rawg-key">Chave API RAWG.io (opcional)</label>
            <input
              id="rawg-key"
              type="password"
              value={metaSrc.rawg_key}
              onChange={(e) => updateMetaSources({ rawg_key: e.target.value }, false)}
              onBlur={() => save({ ...cfg, metadata_sources: metaSrc })}
            />
            <small className="mut">Catálogo adicional com +850 mil jogos, estúdios, anos e gêneros</small>
          </div>
        </div>
      </div>

      <div className="card form upd-card stagger" style={{ ...stagger(3), marginTop: 16 }}>
        <div className="row between">
          <div>
            <div className="kicker" style={{ marginBottom: 4 }}>Atualizações</div>
            <h2 className="ov-sec-title">Versão do VONRYX</h2>
          </div>
          <span className="tag year">{formatVersionBuild(upd?.current_version ?? "0.3.2")}</span>
        </div>

        <div className="upd-status-row">
          <div className="grow">
            <b>
              {upd?.state === "checking" && "Verificando novas versões…"}
              {upd?.state === "downloading" &&
                `Recebendo ${formatUpdateLabel(upd.current_version, upd.version)} em segundo plano (${upd.pct}%)`}
              {upd?.state === "ready" &&
                (cap?.active && upd.install_on_game_exit
                  ? `${formatUpdateLabel(upd.current_version, upd.version)} agendada para ao fechar ${cap.game_name}`
                  : `${formatUpdateLabel(upd.current_version, upd.version)} pronta para instalar`)}
              {(upd?.state === "installing" || installingUpd) &&
                `Aplicando ${formatUpdateLabel(upd?.current_version, upd?.version)} e reiniciando…`}
              {upd?.state === "up_to_date" && "Você está usando a versão mais recente"}
              {upd?.state === "error" && "Não foi possível verificar agora"}
              {(!upd || upd.state === "idle") && "Atualizações automáticas ativas"}
            </b>
            <small>
              {upd?.error && (upd.state === "error" || upd.state === "ready")
                ? upd.error
                : upd?.state === "installing" || installingUpd
                  ? "Encerrando monitoramento com segurança, salvando sessão e reiniciando o VONRYX"
                  : upd?.state === "ready"
                    ? cap?.active && upd.install_on_game_exit
                      ? "Será instalada automaticamente quando o jogo fechar — ou clique ao lado para parar agora"
                      : cap?.active
                        ? `Monitorando ${cap.game_name} · parar agora salva sua sessão antes de reiniciar`
                        : "Já baixada e verificada em segundo plano. Basta aceitar para instalar e reiniciar."
                    : "Novas versões chegam e são baixadas sozinhas em segundo plano, nunca durante partidas. Quando prontas, você só aceita e reinicia."}
            </small>
            {upd?.last_checked && (
              <small style={{ display: "block", marginTop: 4, opacity: 0.72 }}>
                Última verificação: {new Date(upd.last_checked).toLocaleString("pt-BR")}
              </small>
            )}
          </div>

          <div className="upd-actions">
            {upd?.state === "ready" ? (
              <>
                {cap?.active && (
                  <button
                    className="btn ghost sm"
                    disabled={installingUpd}
                    onClick={() => onToggleUpdateOnGameExit(!upd.install_on_game_exit)}
                  >
                    {upd.install_on_game_exit ? "Cancelar agendamento" : "Ao fechar o jogo"}
                  </button>
                )}
                <button className="btn primary" disabled={installingUpd} onClick={onInstallUpdate}>
                  {installingUpd
                    ? "Reiniciando…"
                    : cap?.active
                      ? "Parar monitoramento e reiniciar"
                      : "Aceitar e reiniciar"}
                </button>
              </>
            ) : (
              <button
                className="btn ghost"
                disabled={
                  installingUpd ||
                  upd?.state === "checking" ||
                  upd?.state === "downloading" ||
                  upd?.state === "installing"
                }
                onClick={onCheckUpdates}
              >
                {upd?.state === "checking"
                  ? "Verificando…"
                  : upd?.state === "downloading"
                    ? `Baixando ${upd.pct}%`
                    : upd?.state === "installing" || installingUpd
                      ? "Atualizando…"
                      : "Verificar agora"}
              </button>
            )}
          </div>
        </div>

        {upd?.state === "ready" && extractReleaseHighlights(upd.notes, 3).length > 0 && (
          <ul className="upd-notes">
            {extractReleaseHighlights(upd.notes, 3).map((line, i) => (
              <li key={i}>{line}</li>
            ))}
          </ul>
        )}

        {upd?.state === "downloading" && (
          <div className="upd-bar">
            <div className="upd-bar-fill" style={{ width: `${Math.max(4, upd.pct)}%` }} />
          </div>
        )}
      </div>
    </>
  );
}
