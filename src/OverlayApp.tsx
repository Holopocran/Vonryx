import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, Config, LiveTelemetry, normalizeTheme, OverlayConfig, OverlayRuntime, ThemeId } from "./api";
import "./overlay.css";

const STYLE_LABELS: Record<string, string> = {
  "01": "01 · Laser Pill",
  "02": "02 · Telemetry Strip",
  "03": "03 · Cockpit Card",
  "04": "04 · Stealth Floating",
  "05": "05 · Dynamic Pulse Dock",
  "06": "06 · Pro Telemetry",
};

const DEFAULT_CFG: OverlayConfig = {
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

function fmtTime(s: number) {
  return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
}

function MiniMonolith({ size = 18, theme = "purple-orange" }: { size?: number; theme?: ThemeId }) {
  if (theme === "crimson-cyan") {
    return (
      <svg className="ov-pulse-v" width={size} height={size} viewBox="0 0 120 120" fill="none" aria-hidden="true">
        <polygon points="18,24 31,32 56,92 53,99" fill="#343e4c" />
        <polygon points="18,24 41,24 36,32 31,32" fill="#707e90" />
        <polygon points="41,24 60,65 60,83 36,32" fill="#211218" />
        <polygon points="102,24 89,32 64,92 67,99" fill="#2a3946" />
        <polygon points="79,24 102,24 89,32 84,32" fill="#3ec4de" />
        <polygon points="79,24 84,32 60,83 60,65" fill="#211218" />
        <polygon points="53,99 67,99 64,92 60,83 56,92" fill="#161b24" />
        <path d="M79 24 L102 24 L84 64" stroke="#67e8f9" strokeWidth="2.4" strokeLinejoin="round" strokeLinecap="round" />
        <path d="M60 83 L36 32 M60 83 L84 32" stroke="#ff2d55" strokeWidth="6.5" strokeLinecap="round" opacity="0.76" />
        <path d="M60 83 L36 32 M60 83 L84 32" stroke="#ffe4e8" strokeWidth="2.6" strokeLinecap="round" />
      </svg>
    );
  }
  return (
    <svg className="ov-pulse-v" width={size} height={size} viewBox="0 0 120 120" fill="none" aria-hidden="true">
      <polygon points="18,24 31,32 56,92 53,99" fill="#3a3152" />
      <polygon points="18,24 41,24 36,32 31,32" fill="#776b96" />
      <polygon points="41,24 60,65 60,83 36,32" fill="#1d1430" />
      <polygon points="102,24 89,32 64,92 67,99" fill="#3e2d3b" />
      <polygon points="79,24 102,24 89,32 84,32" fill="#df8947" />
      <polygon points="79,24 84,32 60,83 60,65" fill="#1d1430" />
      <polygon points="53,99 67,99 64,92 60,83 56,92" fill="#1c152e" />
      <path d="M79 24 L102 24 L84 64" stroke="#ff9842" strokeWidth="2.4" strokeLinejoin="round" strokeLinecap="round" />
      <path d="M60 83 L36 32 M60 83 L84 32" stroke="#a855f7" strokeWidth="6.5" strokeLinecap="round" opacity="0.72" />
      <path d="M60 83 L36 32 M60 83 L84 32" stroke="#e9d5ff" strokeWidth="2.6" strokeLinecap="round" />
    </svg>
  );
}

function Spark({
  data,
  w = 210,
  h = 24,
  theme = "purple-orange",
  refreshHz = 60,
}: {
  data: number[];
  w?: number;
  h?: number;
  theme?: ThemeId;
  refreshHz?: number;
}) {
  const hz = Math.max(60, Math.min(1000, refreshHz || 60));
  const targetMs = 1000 / hz;
  const ptsSrc = data.length >= 2 ? data : [targetMs, targetMs, targetMs, targetMs];
  const maxMs = Math.max(Math.max(12, targetMs * 2.6), ...ptsSrc) * 1.1;
  const spikeThreshold = Math.max(12, targetMs * 2.4);
  const pts = ptsSrc.map((v, i) => [
    ((i / (ptsSrc.length - 1)) * w).toFixed(1),
    (h - 3 - Math.min(1, v / maxMs) * (h - 6)).toFixed(1),
  ]);
  const targetY = (h - 3 - Math.min(1, targetMs / maxMs) * (h - 6)).toFixed(1);
  const line = pts.map(([x, y], i) => `${i ? "L" : "M"}${x},${y}`).join("");
  const area = `${line} L${w},${h} L0,${h} Z`;
  const hasSpike = ptsSrc.some((v) => v > spikeThreshold);
  const stroke =
    theme === "crimson-cyan"
      ? hasSpike
        ? "#ff2d55"
        : "#22d3ee"
      : hasSpike
        ? "#ff7a18"
        : "#a855f7";

  return (
    <svg className="spark-svg" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" aria-hidden="true">
      <defs>
        <linearGradient id="ov_sg" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={stroke} stopOpacity="0.34" />
          <stop offset="100%" stopColor={stroke} stopOpacity="0" />
        </linearGradient>
      </defs>
      <line
        x1="0"
        y1={targetY}
        x2={w}
        y2={targetY}
        stroke="rgba(255,255,255,0.12)"
        strokeWidth="1"
        strokeDasharray="3 3"
        vectorEffect="non-scaling-stroke"
      />
      <path d={area} fill="url(#ov_sg)" />
      <path d={line} fill="none" stroke={stroke} strokeWidth="1.8" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}

export default function OverlayApp() {
  const [rt, setRt] = useState<OverlayRuntime>(() => ({
    config: DEFAULT_CFG,
    theme: normalizeTheme(localStorage.getItem("vonryx-theme")),
    preview: false,
    visible: false,
  }));
  const [live, setLive] = useState<LiveTelemetry | null>(null);
  const [sim, setSim] = useState<LiveTelemetry>(() => ({
    active: false,
    preview: true,
    game_name: "Prévia",
    elapsed_s: 142,
    fps: 144,
    low1_fps: 112,
    low01_fps: 94,
    frametime_ms: 6.9,
    gpu_pct: 96,
    gpu_temp_c: 62,
    gpu_clock_mhz: 2840,
    gpu_power_w: 248,
    gpu_fan_pct: 48,
    cpu_pct: 52,
    cpu_temp_c: 59,
    cpu_clock_mhz: 5150,
    cpu_power_w: 68,
    vram_gb: 7.4,
    ram_used_gb: 15.8,
    ram_total_gb: 32,
    graphics_api: "D3D12",
    resolution: "2560×1080",
    fps_source: "PresentMon",
    bottleneck: "GPU",
    stutters: 0,
    stutter_ms: null,
    fallback_mode: false,
    history_ms: Array.from({ length: 42 }, () => 6.9),
  }));
  const [alertText, setAlertText] = useState<string | null>(null);
  const [styleToast, setStyleToast] = useState<string | null>(null);

  const prevStyleRef = useRef<string>(DEFAULT_CFG.style);
  const alertTimerRef = useRef<number | null>(null);
  const toastTimerRef = useRef<number | null>(null);

  const flashAlert = (msg: string) => {
    setAlertText(msg);
    if (alertTimerRef.current) window.clearTimeout(alertTimerRef.current);
    alertTimerRef.current = window.setTimeout(() => setAlertText(null), 3400);
  };

  useEffect(() => {
    const syncThemeAttr = (raw?: string | null) => {
      const t = normalizeTheme(raw);
      localStorage.setItem("vonryx-theme", t);
      document.documentElement.dataset.theme = t;
    };
    const hydrateTelemetry = () => {
      api.overlayTelemetry()
        .then((t) => {
          if (t?.active) setLive(t);
        })
        .catch(() => {});
    };
    api.overlayRuntime().then((r) => {
      prevStyleRef.current = r.config.style;
      syncThemeAttr(r.theme);
      setRt(r);
      if (r.visible && !r.preview) hydrateTelemetry();
    });
    const un = [
      listen<OverlayRuntime>("overlay-config", (e) => {
        const next = e.payload;
        if (prevStyleRef.current && next.config.style !== prevStyleRef.current && next.visible) {
          setStyleToast(STYLE_LABELS[next.config.style] ?? next.config.style);
          if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
          toastTimerRef.current = window.setTimeout(() => setStyleToast(null), 1500);
        }
        prevStyleRef.current = next.config.style;
        syncThemeAttr(next.theme);
        if (!next.visible && !next.preview) {
          setLive(null);
        } else if (next.visible && !next.preview) {
          hydrateTelemetry();
        }
        setRt(next);
      }),
      listen<Config>("config-updated", (e) => {
        const t = normalizeTheme(e.payload.theme);
        syncThemeAttr(t);
        setRt((prev) => ({ ...prev, theme: t }));
      }),
      listen<LiveTelemetry>("overlay-telemetry", (e) => {
        const t = e.payload;
        setLive(t);
        if (t.stutter_ms && t.stutter_ms > 0) {
          flashAlert(`STUTTER ${t.stutter_ms.toFixed(1)}ms · GARGALO ${t.bottleneck}`);
        }
      }),
      listen("overlay-test-stutter", () => {
        const spike = Number((33 + Math.random() * 14).toFixed(1));
        setSim((prev) => ({
          ...prev,
          fps: Math.max(42, Math.round(prev.fps * 0.55)),
          low1_fps: Math.max(36, Math.round(prev.low1_fps * 0.68)),
          frametime_ms: spike,
          stutters: prev.stutters + 1,
          stutter_ms: spike,
          history_ms: [...prev.history_ms.slice(1), spike],
        }));
        flashAlert(`STUTTER ${spike.toFixed(1)}ms · GARGALO GPU`);
      }),
      listen<{ active: boolean }>("capture-status", (e) => {
        if (!e.payload.active) setLive(null);
      }),
    ];
    return () => {
      un.forEach((p) => p.then((f) => f()));
      if (alertTimerRef.current) window.clearTimeout(alertTimerRef.current);
      if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
    };
  }, []);

  // Live preview heartbeat calibrated to monitor refresh rate (e.g. 200 Hz -> ~196 FPS / 5.1 ms)
  useEffect(() => {
    if (!rt.preview || live?.active) return;
    const hz = Math.max(60, Math.min(500, rt.refresh_hz || 144));
    const baseFt = 1000 / Math.max(60, hz * 0.98);
    const id = window.setInterval(() => {
      setSim((prev) => {
        const ft = Number((baseFt + (Math.random() - 0.5) * (baseFt * 0.12)).toFixed(1));
        const fps = Math.round(1000 / Math.max(1, ft));
        return {
          ...prev,
          elapsed_s: prev.elapsed_s + 1,
          fps,
          low1_fps: Math.round(fps * (0.82 + (Math.random() - 0.5) * 0.04)),
          low01_fps: Math.round(fps * (0.71 + (Math.random() - 0.5) * 0.04)),
          frametime_ms: ft,
          gpu_pct: Math.round(95 + (Math.random() - 0.5) * 4),
          gpu_temp_c: Math.round(62 + (Math.random() - 0.5) * 2),
          gpu_clock_mhz: Math.round(2840 + (Math.random() - 0.5) * 40),
          gpu_power_w: Math.round(248 + (Math.random() - 0.5) * 14),
          cpu_pct: Math.round(51 + (Math.random() - 0.5) * 6),
          cpu_clock_mhz: Math.round(5150 + (Math.random() - 0.5) * 80),
          stutter_ms: null,
          history_ms: [...prev.history_ms.slice(1), ft],
        };
      });
    }, 550);
    return () => window.clearInterval(id);
  }, [rt.preview, rt.refresh_hz, live?.active]);

  const theme: ThemeId = normalizeTheme(rt.theme);
  const isCrimson = theme === "crimson-cyan";
  // Nunca renderiza a prévia falsa (144 FPS / PRÉVIA) quando o overlay está em modo real de jogo
  const data = live?.active ? live : rt.preview ? sim : null;
  if (!data) {
    return null;
  }
  const isPreview = !live?.active;
  const isFallback = !isPreview && data.fallback_mode && data.fps <= 0;
  const isWarming = !isPreview && !isFallback && data.fps <= 0;
  const cfg = { ...DEFAULT_CFG, ...rt.config };
  const style = cfg.style || "02";
  const pos = cfg.position || "top-left";
  const posClass = `pos-${pos}`;
  const opacity = Math.max(0.45, Math.min(1, (cfg.opacity ?? 92) / 100));
  const scale = Math.max(0.8, Math.min(1.3, (cfg.scale ?? 100) / 100));
  const scaleOrigin =
    pos === "top-right"
      ? "top right"
      : pos === "bottom-left"
        ? "bottom left"
        : pos === "bottom-right"
          ? "bottom right"
          : "top left";
  const showGpuDetails = cfg.show_gpu_details ?? true;
  const showCpuDetails = cfg.show_cpu_details ?? true;
  const showRam = cfg.show_ram ?? true;
  const showGraph = cfg.show_frametime_graph ?? true;
  const showApi = cfg.show_api ?? true;

  const displayHz = Math.max(60, Math.min(1000, data.refresh_hz || rt.refresh_hz || 60));
  const fpsHigh = Math.max(60, Math.round(displayHz * 0.75));
  const fpsMid = Math.max(45, Math.round(displayHz * 0.45));
  const mainVal = isWarming
    ? "…"
    : isFallback
      ? Math.round(data.gpu_pct ?? 0)
      : Math.round(data.fps);
  const mainUnit = isFallback ? "% GPU" : "FPS";
  const fpsColor = isWarming
    ? isCrimson
      ? "#8e9cb2"
      : "#9a91b3"
    : isFallback
      ? isCrimson
        ? "#22d3ee"
        : "#ff7a18"
      : data.fps >= fpsHigh
        ? "#ffffff"
        : data.fps >= fpsMid
          ? isCrimson
            ? "#cffafe"
            : "#ffd7b5"
          : isCrimson
            ? "#ff2d55"
            : "#ff7a18";
  const gpuVal = data.gpu_pct != null ? `${Math.round(data.gpu_pct)}%` : "—";
  const gpuTemp = data.gpu_temp_c != null ? `${Math.round(data.gpu_temp_c)}°C` : null;
  const gpuClk = data.gpu_clock_mhz != null ? `${Math.round(data.gpu_clock_mhz)} MHz` : null;
  const gpuW = data.gpu_power_w != null ? `${Math.round(data.gpu_power_w)}W` : null;
  const gpuFan = data.gpu_fan_pct != null ? `${Math.round(data.gpu_fan_pct)}%` : null;
  const cpuVal = data.cpu_pct != null ? `${Math.round(data.cpu_pct)}%` : "—";
  const cpuTemp = data.cpu_temp_c != null ? `${Math.round(data.cpu_temp_c)}°C` : null;
  const cpuClk = data.cpu_clock_mhz != null ? `${(data.cpu_clock_mhz / 1000).toFixed(2)} GHz` : null;
  const vramVal = data.vram_gb != null ? `${data.vram_gb.toFixed(1)} GB` : null;
  const ramVal = data.ram_used_gb != null ? `${data.ram_used_gb.toFixed(1)} GB` : null;
  const apiTag = showApi && data.graphics_api ? data.graphics_api : null;
  const low1Label = isWarming || data.low1_fps <= 0 ? "—" : String(Math.round(data.low1_fps));
  const low01Label = isWarming || data.low01_fps <= 0 ? "—" : String(Math.round(data.low01_fps));
  const ftLabel = isWarming || data.frametime_ms <= 0 ? "—" : data.frametime_ms.toFixed(1);
  const timeLabel = isPreview ? "PRÉVIA" : fmtTime(data.elapsed_s);
  const chipLabel = isPreview
    ? "PRÉVIA"
    : isFallback
      ? "ANTI-CHEAT"
      : isWarming
        ? "LENDO FPS"
        : apiTag
          ? apiTag
          : data.bottleneck === "GPU"
            ? "GPU BOUND"
            : data.bottleneck === "CPU"
              ? "CPU BOUND"
              : data.bottleneck.toUpperCase();

  return (
    <div className={`ov-root ${posClass}`} data-theme={theme}>
      <div
        className="ov-wrap"
        style={{
          opacity,
          transform: scale !== 1 ? `scale(${scale})` : undefined,
          transformOrigin: scaleOrigin,
        }}
      >
        {style === "01" && (
          <div className="ov-01">
            <MiniMonolith size={18} theme={theme} />
            <span className="fps" style={{ color: fpsColor }}>
              {mainVal}
              <em>{mainUnit}</em>
            </span>
            <span className="sep" />
            {isFallback ? (
              <>
                {showGpuDetails && gpuTemp && <span className="kv"><b>{gpuTemp}</b></span>}
                <span className="kv">CPU <b>{cpuVal}</b></span>
                {showRam && data.vram_gb != null && <span className="kv">VRAM <b>{data.vram_gb.toFixed(1)}G</b></span>}
              </>
            ) : (
              <>
                <span className="kv">1% <b>{low1Label}</b></span>
                <span className="kv"><b>{ftLabel}</b>ms</span>
                <span className="kv">GPU <b>{gpuVal}</b>{showGpuDetails && gpuTemp ? ` ${gpuTemp}` : ""}</span>
              </>
            )}
            <span className="sep" />
            <span className="rec">
              <i className={`ov-rec-dot ${isPreview ? "preview" : ""}`} />
              {timeLabel}
            </span>
          </div>
        )}

        {style === "02" && (
          <div className="ov-02">
            <div className="top-line" />
            <div className="body">
              <div className="row-top">
                <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                  <MiniMonolith size={21} theme={theme} />
                  <div className="fps-wrap">
                    <span className="fps-num" style={{ color: fpsColor }}>{mainVal}</span>
                    <span className="fps-unit">{mainUnit}</span>
                  </div>
                </div>
                <div className="mini-stats">
                  {isFallback ? (
                    <>
                      <div><small>CPU</small><b>{cpuVal}</b></div>
                      <div><small>VRAM</small><b>{data.vram_gb != null ? `${data.vram_gb.toFixed(1)}G` : "—"}</b></div>
                      <div><small>TEMPO</small><b style={{ color: "var(--ov-sec)" }}>{timeLabel}</b></div>
                    </>
                  ) : (
                    <>
                      <div><small>1% LOW</small><b>{low1Label}</b></div>
                      <div><small>FRAME</small><b>{ftLabel}ms</b></div>
                      <div><small>GPU</small><b style={{ color: "var(--ov-sec)" }}>{gpuVal}</b></div>
                    </>
                  )}
                </div>
              </div>
              {showGraph && (
                <div className="wave-row">
                  <Spark data={data.history_ms} w={210} h={24} theme={theme} refreshHz={displayHz} />
                  <span className="chip">{chipLabel}</span>
                </div>
              )}
              {(showGpuDetails && (gpuTemp || gpuW)) || (showRam && ramVal) ? (
                <div className="ov-02-hw">
                  {showGpuDetails && gpuTemp && <span>GPU <b>{gpuTemp}</b>{gpuW ? ` · ${gpuW}` : ""}</span>}
                  {showCpuDetails && (cpuTemp || cpuClk) && <span>CPU <b>{cpuTemp ?? cpuVal}</b>{cpuClk ? ` · ${cpuClk}` : ""}</span>}
                  {showRam && ramVal && <span>RAM <b>{ramVal}</b></span>}
                </div>
              ) : null}
            </div>
          </div>
        )}

        {style === "03" && (
          <div className="ov-03">
            <div className="top-line" />
            <div className="head">
              <div className="brand">
                <MiniMonolith size={15} theme={theme} />
                <span>VON<b>RYX</b></span>
              </div>
              <span className="timer">
                <i className={`ov-rec-dot ${isPreview ? "preview" : ""}`} />
                {timeLabel}
              </span>
            </div>
            <div className="hero">
              <b style={{ color: fpsColor }}>
                {mainVal}{" "}
                <small style={{ fontSize: 12, color: "var(--ov-sec)", fontFamily: "var(--ov-mono)" }}>
                  {mainUnit}
                </small>
              </b>
              <span>{isFallback ? `CPU ${cpuVal}` : `${ftLabel} ms`}</span>
            </div>
            {!isFallback && showGraph && (
              <div className="spark-pad">
                <Spark data={data.history_ms} w={188} h={28} theme={theme} refreshHz={displayHz} />
              </div>
            )}
            <div className="rows">
              {!isFallback && (
                <div className="r">
                  <span>1% / 0.1% Low</span>
                  <b>{low1Label} / {low01Label}</b>
                </div>
              )}
              <div className="r">
                <span>GPU{showGpuDetails && gpuTemp ? ` · ${gpuTemp}` : ""}</span>
                <b style={{ color: "var(--ov-sec)" }}>
                  {gpuVal}{showGpuDetails && gpuW ? ` · ${gpuW}` : ""}
                </b>
              </div>
              <div className="bar-track">
                <div className="bar-fill" style={{ width: `${Math.min(100, Math.max(0, data.gpu_pct ?? 0))}%` }} />
              </div>
              <div className="r">
                <span>CPU{showCpuDetails && cpuTemp ? ` · ${cpuTemp}` : ""}</span>
                <b style={{ color: "var(--ov-tint-2)" }}>
                  {cpuVal}{showCpuDetails && cpuClk ? ` · ${cpuClk}` : ` · ${data.bottleneck}`}
                </b>
              </div>
              {showRam && (vramVal || ramVal) && (
                <div className="r">
                  <span>VRAM / RAM</span>
                  <b>{vramVal ?? "—"} / {ramVal ?? "—"}</b>
                </div>
              )}
              {!isFallback && (
                <div className="r">
                  <span>Stutters{apiTag ? ` · ${apiTag}` : ""}</span>
                  <b style={{ color: data.stutters > 0 ? "var(--ov-sec)" : "var(--ov-grn)" }}>{data.stutters}</b>
                </div>
              )}
            </div>
          </div>
        )}

        {style === "04" && (
          <div className="ov-04">
            <div className="line1">
              <MiniMonolith size={18} theme={theme} />
              <span className="fps" style={{ color: fpsColor }}>
                {mainVal}
                <small>{mainUnit}</small>
              </span>
              <span className="ms">{isFallback ? `CPU ${cpuVal}` : `${ftLabel} ms`}</span>
            </div>
            <div className="line2">
              {!isFallback && <span>1% <b>{low1Label}</b></span>}
              <span>GPU <b>{gpuVal}</b></span>
              <span className="tag-b">{data.bottleneck}</span>
              <span style={{ display: "inline-flex", alignItems: "center", gap: 4 }}>
                <i className={`ov-rec-dot ${isPreview ? "preview" : ""}`} />
                {timeLabel}
              </span>
            </div>
          </div>
        )}

        {style === "05" && (
          <div className={`ov-05 ${alertText ? "alert" : ""}`}>
            <div className="dock-main">
              <MiniMonolith size={17} theme={theme} />
              <span className="fps" style={{ color: fpsColor }}>
                {mainVal}
                <em>{mainUnit}</em>
              </span>
              <span className="ms">{isFallback ? `CPU ${cpuVal}` : `${ftLabel}ms`}</span>
              {isPreview && <span className="ov-preview-tag">PRÉVIA</span>}
              <i className={`ov-rec-dot ${isPreview ? "preview" : ""}`} />
            </div>
            {alertText && (
              <div className="alert-drawer">
                <span className="alert-badge">ALERTA</span>
                <span>{alertText}</span>
              </div>
            )}
          </div>
        )}

        {style === "06" && (
          <div className="ov-06">
            <div className="top-line" />
            <div className="ov-06-head">
              <div className="ov-06-brand">
                <MiniMonolith size={14} theme={theme} />
                <span>VON<b>RYX</b></span>
                {apiTag && <em className="ov-06-api">{apiTag}</em>}
                {data.fps_source === "RTSS" && <em className="ov-06-api rtss">RTSS</em>}
              </div>
              <span className="ov-06-time">
                <i className={`ov-rec-dot ${isPreview ? "preview" : ""}`} />
                {timeLabel}
              </span>
            </div>

            <div className="ov-06-rows">
              <div className="ov-06-row">
                <span className="lbl gpu">GPU</span>
                <div className="vals">
                  {showGpuDetails && gpuTemp && <b className="hi">{gpuTemp}</b>}
                  <b>{gpuVal}</b>
                  {showGpuDetails && gpuClk && <span className="dim">{gpuClk}</span>}
                  {showGpuDetails && gpuW && <span className="w">{gpuW}</span>}
                  {showGpuDetails && !gpuW && gpuFan && <span className="dim">FAN {gpuFan}</span>}
                </div>
              </div>

              {showRam && vramVal && (
                <div className="ov-06-row">
                  <span className="lbl gpu">MEM</span>
                  <div className="vals">
                    <b>{vramVal}</b>
                    {showGpuDetails && gpuFan && gpuW && <span className="dim">FAN {gpuFan}</span>}
                  </div>
                </div>
              )}

              <div className="ov-06-row">
                <span className="lbl cpu">CPU</span>
                <div className="vals">
                  {showCpuDetails && cpuTemp && <b className="hi">{cpuTemp}</b>}
                  <b>{cpuVal}</b>
                  {showCpuDetails && cpuClk && <span className="dim">{cpuClk}</span>}
                  {showCpuDetails && data.cpu_power_w != null && (
                    <span className="w">{Math.round(data.cpu_power_w)}W</span>
                  )}
                </div>
              </div>

              {showRam && ramVal && (
                <div className="ov-06-row">
                  <span className="lbl cpu">RAM</span>
                  <div className="vals">
                    <b>{ramVal}</b>
                    {data.ram_total_gb != null && (
                      <span className="dim">/ {Math.round(data.ram_total_gb)} GB</span>
                    )}
                  </div>
                </div>
              )}

              <div className="ov-06-sep" />

              <div className="ov-06-row fps-row">
                <span className="lbl fps">{apiTag ?? "FPS"}</span>
                <div className="vals">
                  <strong className="big-fps" style={{ color: fpsColor }}>
                    {mainVal} <em>{mainUnit}</em>
                  </strong>
                  {!isFallback && <span className="ms-val">{ftLabel} ms</span>}
                </div>
              </div>

              {!isFallback && (
                <div className="ov-06-row lows-row">
                  <span className="lbl dim">LOW</span>
                  <div className="vals">
                    <span className="dim">1%</span> <b>{low1Label}</b>
                    <span className="dim">0.1%</span> <b>{low01Label}</b>
                    {data.stutters > 0 && <span className="stut">⚡{data.stutters}</span>}
                  </div>
                </div>
              )}
            </div>

            {!isFallback && showGraph && (
              <div className="ov-06-graph">
                <Spark data={data.history_ms} w={252} h={26} theme={theme} refreshHz={displayHz} />
              </div>
            )}
          </div>
        )}

        {styleToast && <div className="ov-style-toast">{styleToast}</div>}
      </div>
    </div>
  );
}
