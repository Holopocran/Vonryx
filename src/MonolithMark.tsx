import { createContext, useContext, useId } from "react";
import { ThemeId } from "./api";

export type MonolithMode = "ignite" | "pulse" | "hover" | "static";

export const ThemeContext = createContext<ThemeId>("purple-orange");

const MONOLITH_PALETTES = {
  "purple-orange": {
    tile: ["#1e1733", "#0f0b1a", "#07050c"],
    rim: ["#63518f", "#2e2447", "#181226"],
    metalL: ["#423959", "#201a30", "#0f0c17"],
    metalR: ["#46323e", "#20192e", "#0e0b16"],
    topL: ["#7b6f99", "#312945"],
    topR: ["#df8947", "#6e4b52", "#2f2742"],
    accentTop: ["#a6817a", "#ff9442", "#ffd2a6"],
    accentSide: ["#ffba7a", "#ff7a18"],
    chamferStroke: "rgba(255, 166, 94, 0.58)",
    innerBase: ["#161124", "#221b36"],
    coreWash: "#a855f7",
    tipOuter: "#1a142b",
    tipInner: "#32284d",
    spark: "#a855f7",
    beamGlow: "#a855f7",
    beamCore: "#c084fc",
    beamFil: "#f3e8ff",
  },
  "crimson-cyan": {
    tile: ["#18202c", "#0d1118", "#06070c"],
    rim: ["#566578", "#263040", "#121822"],
    metalL: ["#3c4654", "#1b212c", "#0c0f15"],
    metalR: ["#2e3e4a", "#19202b", "#0b0e14"],
    topL: ["#738091", "#2a323f"],
    topR: ["#3ec4de", "#375466", "#26303d"],
    accentTop: ["#6798a8", "#22d3ee", "#cffafe"],
    accentSide: ["#67e8f9", "#22d3ee"],
    chamferStroke: "rgba(103, 232, 249, 0.58)",
    innerBase: ["#191016", "#28151d"],
    coreWash: "#ff2d55",
    tipOuter: "#131720",
    tipInner: "#28303f",
    spark: "#ff2d55",
    beamGlow: "#ff2d55",
    beamCore: "#ff5c7c",
    beamFil: "#ffe4e8",
  },
  "emerald-gold": {
    tile: ["#10241b", "#09140f", "#040a07"],
    rim: ["#336e55", "#1c3b2e", "#0d1c15"],
    metalL: ["#234536", "#11241c", "#08120e"],
    metalR: ["#3d331d", "#1b211a", "#09100d"],
    topL: ["#58967c", "#1e3a2e"],
    topR: ["#e6a83e", "#6e5a31", "#1d3328"],
    accentTop: ["#9c8a56", "#f59e0b", "#fef3c7"],
    accentSide: ["#fcd34d", "#f59e0b"],
    chamferStroke: "rgba(252, 211, 77, 0.58)",
    innerBase: ["#0b1a13", "#122b1f"],
    coreWash: "#10b981",
    tipOuter: "#0c1c15",
    tipInner: "#1e3d2f",
    spark: "#10b981",
    beamGlow: "#10b981",
    beamCore: "#34d399",
    beamFil: "#d1fae5",
  },
  "cobalt-magenta": {
    tile: ["#141d3b", "#0a1024", "#050712"],
    rim: ["#3f5899", "#202e59", "#0f152b"],
    metalL: ["#283b66", "#131d36", "#090e1c"],
    metalR: ["#472341", "#1a1833", "#0a0d1c"],
    topL: ["#6388cc", "#223357"],
    topR: ["#e866ab", "#6b3b66", "#212e54"],
    accentTop: ["#8c6b96", "#ec4899", "#fce7f3"],
    accentSide: ["#f472b6", "#ec4899"],
    chamferStroke: "rgba(244, 114, 182, 0.58)",
    innerBase: ["#0f162e", "#182347"],
    coreWash: "#3b82f6",
    tipOuter: "#0f1730",
    tipInner: "#233463",
    spark: "#3b82f6",
    beamGlow: "#3b82f6",
    beamCore: "#60a5fa",
    beamFil: "#dbeafe",
  },
  "amber-ice": {
    tile: ["#261d11", "#140f09", "#090704"],
    rim: ["#7d5f33", "#3d2e1b", "#1c150c"],
    metalL: ["#4d3a20", "#241b0f", "#120d07"],
    metalR: ["#203847", "#1e1a14", "#100d09"],
    topL: ["#bd8e48", "#3f301a"],
    topR: ["#5cc6f2", "#3b657a", "#382b1a"],
    accentTop: ["#6ca2ba", "#38bdf8", "#e0f2fe"],
    accentSide: ["#7dd3fc", "#38bdf8"],
    chamferStroke: "rgba(125, 211, 252, 0.58)",
    innerBase: ["#1f170b", "#302311"],
    coreWash: "#f59e0b",
    tipOuter: "#1c150b",
    tipInner: "#3b2c16",
    spark: "#f59e0b",
    beamGlow: "#f59e0b",
    beamCore: "#fbbf24",
    beamFil: "#fef3c7",
  },
  "lime-violet": {
    tile: ["#182413", "#0d140a", "#060905"],
    rim: ["#52753b", "#2a3d1f", "#141d0f"],
    metalL: ["#344722", "#182111", "#0c1108"],
    metalR: ["#352852", "#1b1c26", "#0c0f0c"],
    topL: ["#82b048", "#2d3d1d"],
    topR: ["#9d7df5", "#54457d", "#29361f"],
    accentTop: ["#887eb0", "#8b5cf6", "#ede9fe"],
    accentSide: ["#a78bfa", "#8b5cf6"],
    chamferStroke: "rgba(167, 139, 250, 0.58)",
    innerBase: ["#141e0e", "#203016"],
    coreWash: "#84cc16",
    tipOuter: "#131c0e",
    tipInner: "#2c3f1e",
    spark: "#84cc16",
    beamGlow: "#84cc16",
    beamCore: "#a3e635",
    beamFil: "#ecfccb",
  },
  "teal-coral": {
    tile: ["#0f2329", "#081317", "#04090b"],
    rim: ["#2f6b75", "#1a3940", "#0c1c20"],
    metalL: ["#1f4045", "#102124", "#081214"],
    metalR: ["#472530", "#1b1d24", "#091013"],
    topL: ["#4ea6a3", "#1c3a3e"],
    topR: ["#ed7c8e", "#70424f", "#1a3438"],
    accentTop: ["#9c7682", "#fb7185", "#ffe4e6"],
    accentSide: ["#fda4af", "#fb7185"],
    chamferStroke: "rgba(253, 164, 175, 0.58)",
    innerBase: ["#0a1d20", "#112f33"],
    coreWash: "#14b8a6",
    tipOuter: "#0b1c20",
    tipInner: "#1b3e44",
    spark: "#14b8a6",
    beamGlow: "#14b8a6",
    beamCore: "#2dd4bf",
    beamFil: "#ccfbf1",
  },
  "titanium-ember": {
    tile: ["#1e1e26", "#111116", "#070709"],
    rim: ["#666a78", "#30323c", "#16161c"],
    metalL: ["#41444f", "#1e2026", "#0e0f12"],
    metalR: ["#45242d", "#1f1a1f", "#0e0d10"],
    topL: ["#a2a8b8", "#343740"],
    topR: ["#eb5b74", "#6e3844", "#2f313b"],
    accentTop: ["#a37c86", "#f43f5e", "#ffe4e6"],
    accentSide: ["#fb7185", "#f43f5e"],
    chamferStroke: "rgba(251, 113, 133, 0.58)",
    innerBase: ["#15161c", "#23252e"],
    coreWash: "#e2e8f0",
    tipOuter: "#15161b",
    tipInner: "#2d303b",
    spark: "#e2e8f0",
    beamGlow: "#cbd5e1",
    beamCore: "#f1f5f9",
    beamFil: "#ffffff",
  },
} as const;

export function MonolithMark({
  size = 24,
  mode = "static",
  withBadge = false,
  theme,
  className = "",
}: {
  size?: number;
  mode?: MonolithMode;
  withBadge?: boolean;
  theme?: ThemeId;
  className?: string;
}) {
  const ctxTheme = useContext(ThemeContext);
  const activeTheme: ThemeId = theme ?? ctxTheme;
  const p = MONOLITH_PALETTES[activeTheme];
  const rawId = useId();
  const id = `vm_${rawId.replace(/[^a-zA-Z0-9_]/g, "")}`;
  const compact = size <= 28;
  const glowW = compact ? 5.2 : 4.2;
  const coreW = compact ? 3.0 : 2.2;
  const filW = compact ? 1.25 : 0.9;

  return (
    <svg
      className={`v-monolith mode-${mode} ${className}`.trim()}
      width={size}
      height={size}
      viewBox="0 0 120 120"
      fill="none"
      aria-hidden="true"
    >
      <defs>
        <linearGradient id={`${id}_tile`} x1="60" y1="4" x2="60" y2="116" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor={p.tile[0]} />
          <stop offset="45%" stopColor={p.tile[1]} />
          <stop offset="100%" stopColor={p.tile[2]} />
        </linearGradient>
        <linearGradient id={`${id}_rim`} x1="60" y1="4" x2="60" y2="116" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor={p.rim[0]} />
          <stop offset="42%" stopColor={p.rim[1]} />
          <stop offset="100%" stopColor={p.rim[2]} />
        </linearGradient>

        <linearGradient id={`${id}_metalL`} x1="18" y1="24" x2="56" y2="96" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor={p.metalL[0]} />
          <stop offset="48%" stopColor={p.metalL[1]} />
          <stop offset="100%" stopColor={p.metalL[2]} />
        </linearGradient>
        <linearGradient id={`${id}_metalR`} x1="102" y1="24" x2="64" y2="96" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor={p.metalR[0]} />
          <stop offset="32%" stopColor={p.metalR[1]} />
          <stop offset="100%" stopColor={p.metalR[2]} />
        </linearGradient>

        <linearGradient id={`${id}_topL`} x1="18" y1="24" x2="41" y2="32" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor={p.topL[0]} />
          <stop offset="100%" stopColor={p.topL[1]} />
        </linearGradient>
        <linearGradient id={`${id}_topR`} x1="102" y1="24" x2="79" y2="32" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor={p.topR[0]} />
          <stop offset="42%" stopColor={p.topR[1]} />
          <stop offset="100%" stopColor={p.topR[2]} />
        </linearGradient>

        <linearGradient id={`${id}_accentTop`} x1="79" y1="24" x2="102" y2="24" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor={p.accentTop[0]} stopOpacity="0.35" />
          <stop offset="65%" stopColor={p.accentTop[1]} stopOpacity="0.85" />
          <stop offset="100%" stopColor={p.accentTop[2]} stopOpacity="0.96" />
        </linearGradient>
        <linearGradient id={`${id}_accentSide`} x1="102" y1="24" x2="79" y2="74" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor={p.accentSide[0]} stopOpacity="0.92" />
          <stop offset="45%" stopColor={p.accentSide[1]} stopOpacity="0.52" />
          <stop offset="100%" stopColor={p.accentSide[1]} stopOpacity="0" />
        </linearGradient>

        <linearGradient id={`${id}_innerBase`} x1="60" y1="84" x2="60" y2="24" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor={p.innerBase[0]} />
          <stop offset="100%" stopColor={p.innerBase[1]} />
        </linearGradient>
        <radialGradient id={`${id}_coreWash`} cx="60" cy="68" r="34" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor={p.coreWash} stopOpacity="0.48" />
          <stop offset="65%" stopColor={p.coreWash} stopOpacity="0.16" />
          <stop offset="100%" stopColor={p.coreWash} stopOpacity="0" />
        </radialGradient>

        <filter id={`${id}_coreGlow`} x="-45%" y="-45%" width="190%" height="190%">
          <feGaussianBlur stdDeviation="3.6" result="b1" />
          <feGaussianBlur stdDeviation="1.3" result="b2" />
          <feMerge>
            <feMergeNode in="b1" />
            <feMergeNode in="b2" />
            <feMergeNode in="SourceGraphic" />
          </feMerge>
        </filter>
      </defs>

      {withBadge && (
        <>
          <rect
            x="4"
            y="4"
            width="112"
            height="112"
            rx="26"
            fill={`url(#${id}_tile)`}
            stroke={`url(#${id}_rim)`}
            strokeWidth="1.8"
          />
          <rect
            x="6"
            y="6"
            width="108"
            height="108"
            rx="24"
            fill="none"
            stroke="rgba(255,255,255,0.04)"
            strokeWidth="1"
          />
        </>
      )}

      <polygon points="18,24 31,32 56,92 53,99" fill={`url(#${id}_metalL)`} />
      <polygon points="18,24 41,24 36,32 31,32" fill={`url(#${id}_topL)`} />
      <polygon points="41,24 60,65 60,83 36,32" fill={`url(#${id}_innerBase)`} />

      <polygon points="102,24 89,32 64,92 67,99" fill={`url(#${id}_metalR)`} />
      <polygon points="79,24 102,24 89,32 84,32" fill={`url(#${id}_topR)`} />
      <polygon points="79,24 84,32 60,83 60,65" fill={`url(#${id}_innerBase)`} />

      <polygon
        className="v-inner-wash"
        points="41,24 60,65 79,24 84,32 60,83 36,32"
        fill={`url(#${id}_coreWash)`}
      />

      <polygon points="53,99 67,99 64,92 60,83 56,92" fill={p.tipOuter} />
      <polygon points="56,92 60,83 64,92" fill={p.tipInner} />

      <path d="M18 24 L53 99 L67 99 L102 24" stroke="rgba(255,255,255,0.08)" strokeWidth="0.9" fill="none" />

      <path d="M79 24 L102 24" stroke={`url(#${id}_accentTop)`} strokeWidth="1.25" strokeLinecap="round" />
      <path d="M102 24 L89 32 L84 32" stroke={p.chamferStroke} strokeWidth="1" strokeLinejoin="round" fill="none" />
      <path d="M102 24 L79 74" stroke={`url(#${id}_accentSide)`} strokeWidth="1.25" strokeLinecap="round" />

      <circle className="v-core-spark" cx="60" cy="83" r="4" fill={p.spark} filter={`url(#${id}_coreGlow)`} />

      <path className="v-beam-glow" pathLength={100} d="M60 83 L36 32" stroke={p.beamGlow} strokeWidth={glowW} strokeLinecap="round" filter={`url(#${id}_coreGlow)`} />
      <path className="v-beam-glow" pathLength={100} d="M60 83 L84 32" stroke={p.beamGlow} strokeWidth={glowW} strokeLinecap="round" filter={`url(#${id}_coreGlow)`} />

      <path className="v-beam" pathLength={100} d="M60 83 L36 32" stroke={p.beamCore} strokeWidth={coreW} strokeLinecap="round" />
      <path className="v-beam" pathLength={100} d="M60 83 L84 32" stroke={p.beamCore} strokeWidth={coreW} strokeLinecap="round" />

      <path className="v-beam" pathLength={100} d="M60 83 L36 32" stroke={p.beamFil} strokeWidth={filW} strokeLinecap="round" />
      <path className="v-beam" pathLength={100} d="M60 83 L84 32" stroke={p.beamFil} strokeWidth={filW} strokeLinecap="round" />
    </svg>
  );
}

/** 2B Border-Beam loader: active-theme neon beams orbiting the monolith tile while the inner V pulses */
export function MonolithLoader({ size = 118, label }: { size?: number; label?: string }) {
  const iconSize = Math.round(size * 0.78);
  return (
    <div className="monolith-loader">
      <div className="beam-tile" style={{ width: size, height: size }}>
        <div className="beam-halo" aria-hidden="true">
          <div className="beam-rotator" />
        </div>
        <div className="beam-border" aria-hidden="true">
          <div className="beam-rotator" />
        </div>
        <div className="beam-inner" />
        <div className="beam-slot">
          <MonolithMark size={iconSize} mode="pulse" />
        </div>
      </div>
      {label && <span className="monolith-loader-label">{label}</span>}
    </div>
  );
}

export function SplashScreen({ fading, onSkip }: { fading: boolean; onSkip: () => void }) {
  return (
    <div className={`splash ${fading ? "out" : ""}`} data-tauri-drag-region onClick={onSkip}>
      <div className="splash-core">
        <MonolithMark size={132} mode="ignite" withBadge />
        <div className="splash-word">
          VON<b>RYX</b>
        </div>
        <div className="splash-sub">Telemetria &amp; Diagnóstico</div>
      </div>
    </div>
  );
}
