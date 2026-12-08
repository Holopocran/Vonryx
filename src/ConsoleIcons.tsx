import { PadKind } from "./useGamepadNav";

export type ConsoleGlyphRole = "accept" | "back" | "card" | "fav" | "lb" | "rb" | "lt" | "rt" | "guide";

const SHOULDER_LABELS: Record<"lb" | "rb" | "lt" | "rt" | "guide", Record<PadKind, string>> = {
  lb: { ps5: "L1", xbox: "LB", switch: "L" },
  rb: { ps5: "R1", xbox: "RB", switch: "R" },
  lt: { ps5: "L2", xbox: "LT", switch: "ZL" },
  rt: { ps5: "R2", xbox: "RT", switch: "ZR" },
  guide: { ps5: "PS", xbox: "XB", switch: "+" },
};

/**
 * Ícone de botão no estilo Console Solid Pill (pílula grafite escura com cor sutil nos botões principais),
 * adaptando automaticamente entre PS5 DualSense, Xbox Series e Nintendo Switch.
 */
export function PadGlyph({
  kind,
  role,
  size = 20,
}: {
  kind: PadKind;
  role: ConsoleGlyphRole;
  size?: number;
}) {
  if (role === "lb" || role === "rb" || role === "lt" || role === "rt" || role === "guide") {
    const label = SHOULDER_LABELS[role][kind];
    const accent = role === "guide" ? (kind === "ps5" ? "#c084fc" : kind === "xbox" ? "#4ade80" : "#fb923c") : "#ededed";
    return (
      <svg className="cm-glyph" width={size + 6} height={size} viewBox="0 0 28 22" fill="none" aria-hidden="true">
        <rect x="1.5" y="3" width="25" height="16" rx="5" fill="#232325" stroke="rgba(255,255,255,0.22)" strokeWidth="1.4" />
        <text
          x="14"
          y="14.2"
          textAnchor="middle"
          fill={accent}
          fontSize="8.5"
          fontWeight="700"
          fontFamily="var(--font-sans)"
        >
          {label}
        </text>
      </svg>
    );
  }

  if (kind === "ps5") {
    const colorMap: Record<"accept" | "back" | "card" | "fav", string> = {
      accept: "#60a5fa",
      back: "#f87171",
      card: "#f472b6",
      fav: "#4ade80",
    };
    const fg = colorMap[role];
    return (
      <svg className="cm-glyph" width={size} height={size} viewBox="0 0 24 24" fill="none" aria-hidden="true">
        <circle cx="12" cy="12" r="9.5" fill="#232325" stroke="rgba(255,255,255,0.22)" strokeWidth="1.5" />
        {role === "accept" && <path d="M9 9l6 6M15 9l-6 6" stroke={fg} strokeWidth="2.1" strokeLinecap="round" />}
        {role === "back" && <circle cx="12" cy="12" r="4" stroke={fg} strokeWidth="2.1" />}
        {role === "card" && <rect x="8.5" y="8.5" width="7" height="7" rx="0.8" stroke={fg} strokeWidth="2.1" />}
        {role === "fav" && <path d="M12 8l4 7H8l4-7z" stroke={fg} strokeWidth="2" strokeLinejoin="round" />}
      </svg>
    );
  }

  const labelMap: Record<PadKind, Record<"accept" | "back" | "card" | "fav", { t: string; c: string }>> = {
    xbox: {
      accept: { t: "A", c: "#4ade80" },
      back: { t: "B", c: "#f87171" },
      card: { t: "X", c: "#60a5fa" },
      fav: { t: "Y", c: "#facc15" },
    },
    switch: {
      accept: { t: "B", c: "#ededed" },
      back: { t: "A", c: "#ededed" },
      card: { t: "Y", c: "#ededed" },
      fav: { t: "X", c: "#ededed" },
    },
    ps5: {
      accept: { t: "✕", c: "#60a5fa" },
      back: { t: "○", c: "#f87171" },
      card: { t: "□", c: "#f472b6" },
      fav: { t: "△", c: "#4ade80" },
    },
  };
  const { t, c } = labelMap[kind][role];
  return (
    <svg className="cm-glyph" width={size} height={size} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <circle cx="12" cy="12" r="9.5" fill="#232325" stroke="rgba(255,255,255,0.22)" strokeWidth="1.5" />
      <text x="12" y="15.6" textAnchor="middle" fill={c} fontSize="10.5" fontWeight="800" fontFamily="var(--font-sans)">
        {t}
      </text>
    </svg>
  );
}

/** Silhueta linear Monolith Line do controle ativo para a barra superior do console. */
export function PadSilhouette({ kind, size = 16 }: { kind: PadKind; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {kind === "ps5" && (
        <>
          <path d="M5.5 14.5l1.2-5.2A3 3 0 019.6 7h4.8a3 3 0 012.9 2.3l1.2 5.2a2.2 2.2 0 01-3.8 1.9L13.5 15h-3l-1.2 1.4a2.2 2.2 0 01-3.8-1.9z" />
          <rect x="9.5" y="7.8" width="5" height="2.6" rx="0.6" />
          <circle cx="9.5" cy="12.5" r="0.8" />
          <circle cx="14.5" cy="12.5" r="0.8" />
        </>
      )}
      {kind === "xbox" && (
        <>
          <path d="M5 14.2l1.3-5A3.2 3.2 0 019.4 6.8h5.2a3.2 3.2 0 013.1 2.4l1.3 5a2.1 2.1 0 01-3.6 1.9L14 14.6h-4l-1.4 1.5a2.1 2.1 0 01-3.6-1.9z" />
          <circle cx="8.6" cy="10.2" r="1" />
          <circle cx="13.8" cy="12.4" r="1" />
        </>
      )}
      {kind === "switch" && (
        <>
          <rect x="3.5" y="6.5" width="17" height="11" rx="4" />
          <circle cx="8" cy="12" r="1.1" />
          <path d="M15 10.5v3M13.5 12h3" />
        </>
      )}
    </svg>
  );
}

/** Ícone minimalista monocromático Monolith Line para representar a loja ou emulador sem poluir a arte da capa. */
export function StoreGlyph({ launcher, size = 13 }: { launcher: string; size?: number }) {
  const low = (launcher || "").toLowerCase();
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {low.includes("steam") ? (
        <>
          <circle cx="12" cy="12" r="9" />
          <circle cx="14.5" cy="9.5" r="2.3" />
          <path d="M4.5 14.5l4.5 2a2.2 2.2 0 003-2l1.5-2.5" />
        </>
      ) : low.includes("xbox") || low.includes("microsoft") || low.includes("game pass") ? (
        <>
          <circle cx="12" cy="12" r="9" />
          <path d="M7.5 7.5c2.5 2 6.5 6.5 9 9M16.5 7.5c-2.5 2-6.5 6.5-9 9" />
        </>
      ) : low.includes("epic") ? (
        <>
          <path d="M6 3.5h12v11.5l-6 5.5-6-5.5V3.5z" />
          <path d="M9.5 8.5h5M9.5 12h4" />
        </>
      ) : low.includes("gog") ? (
        <>
          <rect x="4" y="4" width="16" height="16" rx="4" />
          <circle cx="12" cy="12" r="3.4" />
        </>
      ) : low.includes("ps") || low.includes("pcsx2") || low.includes("rpcs3") || low.includes("shadps4") || low.includes("ppsspp") || low.includes("duckstation") || low.includes("switch") || low.includes("cemu") || low.includes("dolphin") || low.includes("xenia") ? (
        <>
          <rect x="5" y="3" width="14" height="18" rx="2" />
          <rect x="7.5" y="5.5" width="9" height="6" rx="1" />
          <circle cx="9" cy="16" r="0.9" />
          <path d="M14 15.5h2M15 14.5v2" />
        </>
      ) : (
        <>
          <rect x="3.5" y="4.5" width="17" height="15" rx="2.5" />
          <path d="M3.5 9h17M8.5 13.5l2.2 1.8-2.2 1.8" />
        </>
      )}
    </svg>
  );
}

export const ConsoleNavIcons = {
  fullscreen: (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />
    </svg>
  ),
  gamepad: (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect x="3" y="6.5" width="18" height="11" rx="4.5" />
      <path d="M7.5 12h3M9 10.5v3M14.5 11.2h.01M16.5 12.8h.01" />
    </svg>
  ),
  search: (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <circle cx="10.5" cy="10.5" r="6.5" />
      <path d="M15.5 15.5L20.5 20.5" />
    </svg>
  ),
  play: (
    <svg width="14" height="14" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
      <path d="M4 2.8L13 8 4 13.2V2.8z" />
    </svg>
  ),
  star: (filled: boolean) => (
    <svg width="15" height="15" viewBox="0 0 24 24" fill={filled ? "currentColor" : "none"} stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M12 3.2l2.6 5.3 5.8.8-4.2 4.1 1 5.8L12 16.5l-5.2 2.7 1-5.8-4.2-4.1 5.8-.8L12 3.2z" />
    </svg>
  ),
  close: (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" aria-hidden="true">
      <path d="M6 6l12 12M18 6L6 18" />
    </svg>
  ),
  exit: (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M9 21H5a2 2 0 01-2-2V5a2 2 0 012-2h4M16 17l5-5-5-5M21 12H9" />
    </svg>
  ),
  grid: (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect x="3.5" y="3.5" width="7" height="7" rx="1.5" />
      <rect x="13.5" y="3.5" width="7" height="7" rx="1.5" />
      <rect x="3.5" y="13.5" width="7" height="7" rx="1.5" />
      <rect x="13.5" y="13.5" width="7" height="7" rx="1.5" />
    </svg>
  ),
};
