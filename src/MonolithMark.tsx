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
