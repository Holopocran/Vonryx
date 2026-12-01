import { useId } from "react";

export type MonolithMode = "ignite" | "pulse" | "hover" | "static";

export function MonolithMark({
  size = 24,
  mode = "static",
  withBadge = false,
  className = "",
}: {
  size?: number;
  mode?: MonolithMode;
  withBadge?: boolean;
  className?: string;
}) {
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
          <stop offset="0%" stopColor="#1e1733" />
          <stop offset="45%" stopColor="#0f0b1a" />
          <stop offset="100%" stopColor="#07050c" />
        </linearGradient>
        <linearGradient id={`${id}_rim`} x1="60" y1="4" x2="60" y2="116" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#63518f" />
          <stop offset="42%" stopColor="#2e2447" />
          <stop offset="100%" stopColor="#181226" />
        </linearGradient>

        <linearGradient id={`${id}_metalL`} x1="18" y1="24" x2="56" y2="96" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#423959" />
          <stop offset="48%" stopColor="#201a30" />
          <stop offset="100%" stopColor="#0f0c17" />
        </linearGradient>
        <linearGradient id={`${id}_metalR`} x1="102" y1="24" x2="64" y2="96" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#46323e" />
          <stop offset="32%" stopColor="#20192e" />
          <stop offset="100%" stopColor="#0e0b16" />
        </linearGradient>

        <linearGradient id={`${id}_topL`} x1="18" y1="24" x2="41" y2="32" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#7b6f99" />
          <stop offset="100%" stopColor="#312945" />
        </linearGradient>
        <linearGradient id={`${id}_topR`} x1="102" y1="24" x2="79" y2="32" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#df8947" />
          <stop offset="42%" stopColor="#6e4b52" />
          <stop offset="100%" stopColor="#2f2742" />
        </linearGradient>

        {/* Static subtle warm solar-orange metallic edge reflection on upper-right chamfer */}
        <linearGradient id={`${id}_accentTop`} x1="79" y1="24" x2="102" y2="24" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#a6817a" stopOpacity="0.35" />
          <stop offset="65%" stopColor="#ff9442" stopOpacity="0.85" />
          <stop offset="100%" stopColor="#ffd2a6" stopOpacity="0.96" />
        </linearGradient>
        <linearGradient id={`${id}_accentSide`} x1="102" y1="24" x2="79" y2="74" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#ffba7a" stopOpacity="0.92" />
          <stop offset="45%" stopColor="#ff7a18" stopOpacity="0.52" />
          <stop offset="100%" stopColor="#ff7a18" stopOpacity="0" />
        </linearGradient>

        <linearGradient id={`${id}_innerBase`} x1="60" y1="84" x2="60" y2="24" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#161124" />
          <stop offset="100%" stopColor="#221b36" />
        </linearGradient>
        <radialGradient id={`${id}_coreWash`} cx="60" cy="68" r="34" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#a855f7" stopOpacity="0.48" />
          <stop offset="65%" stopColor="#a855f7" stopOpacity="0.16" />
          <stop offset="100%" stopColor="#a855f7" stopOpacity="0" />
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

      {/* Faceted violet-obsidian monolith */}
      <polygon points="18,24 31,32 56,92 53,99" fill={`url(#${id}_metalL)`} />
      <polygon points="18,24 41,24 36,32 31,32" fill={`url(#${id}_topL)`} />
      <polygon points="41,24 60,65 60,83 36,32" fill={`url(#${id}_innerBase)`} />

      <polygon points="102,24 89,32 64,92 67,99" fill={`url(#${id}_metalR)`} />
      <polygon points="79,24 102,24 89,32 84,32" fill={`url(#${id}_topR)`} />
      <polygon points="79,24 84,32 60,83 60,65" fill={`url(#${id}_innerBase)`} />

      {/* Inner ultraviolet ambient bounce */}
      <polygon
        className="v-inner-wash"
        points="41,24 60,65 79,24 84,32 60,83 36,32"
        fill={`url(#${id}_coreWash)`}
      />

      {/* Forged bottom tip */}
      <polygon points="53,99 67,99 64,92 60,83 56,92" fill="#1a142b" />
      <polygon points="56,92 60,83 64,92" fill="#32284d" />

      <path d="M18 24 L53 99 L67 99 L102 24" stroke="rgba(255,255,255,0.08)" strokeWidth="0.9" fill="none" />

      {/* Static subtle solar-orange chamfer reflection */}
      <path d="M79 24 L102 24" stroke={`url(#${id}_accentTop)`} strokeWidth="1.25" strokeLinecap="round" />
      <path d="M102 24 L89 32 L84 32" stroke="rgba(255, 166, 94, 0.58)" strokeWidth="1" strokeLinejoin="round" fill="none" />
      <path d="M102 24 L79 74" stroke={`url(#${id}_accentSide)`} strokeWidth="1.25" strokeLinecap="round" />

      {/* Center vertex spark */}
      <circle className="v-core-spark" cx="60" cy="83" r="4" fill="#a855f7" filter={`url(#${id}_coreGlow)`} />

      {/* Twin ultraviolet inner V-core rails (from bottom center vertex upward on both arms) */}
      <path className="v-beam-glow" pathLength={100} d="M60 83 L36 32" stroke="#a855f7" strokeWidth={glowW} strokeLinecap="round" filter={`url(#${id}_coreGlow)`} />
      <path className="v-beam-glow" pathLength={100} d="M60 83 L84 32" stroke="#a855f7" strokeWidth={glowW} strokeLinecap="round" filter={`url(#${id}_coreGlow)`} />

      <path className="v-beam" pathLength={100} d="M60 83 L36 32" stroke="#c084fc" strokeWidth={coreW} strokeLinecap="round" />
      <path className="v-beam" pathLength={100} d="M60 83 L84 32" stroke="#c084fc" strokeWidth={coreW} strokeLinecap="round" />

      <path className="v-beam" pathLength={100} d="M60 83 L36 32" stroke="#f3e8ff" strokeWidth={filW} strokeLinecap="round" />
      <path className="v-beam" pathLength={100} d="M60 83 L84 32" stroke="#f3e8ff" strokeWidth={filW} strokeLinecap="round" />
    </svg>
  );
}

/** 2B Border-Beam loader: purple + solar-orange neon beams orbiting the monolith tile while the inner V pulses */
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
