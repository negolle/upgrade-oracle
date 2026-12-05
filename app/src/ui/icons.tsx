// Original line art for the app: slot silhouettes, stat glyphs, currency orbs and the logo.
// Everything here is drawn by hand for Upgrade Oracle; nothing is taken from the game's art.
import { useId, type ReactNode } from "react";

/* ------------------------------------------------------------------ */
/* Slot silhouettes                                                    */
/* ------------------------------------------------------------------ */

export type SilhouetteKind =
  | "helmet" | "body" | "gloves" | "boots" | "belt" | "ring" | "amulet"
  | "sword" | "bow" | "staff" | "spear" | "mace" | "wand" | "shield" | "quiver" | "focus"
  | "flask-life" | "flask-mana" | "charm";

type Shape = { vb: [number, number]; body: string; detail?: string; light?: string };

const SHAPES: Record<SilhouetteKind, Shape> = {
  helmet: {
    vb: [64, 64],
    body:
      "M32 5C19 5 11 15 11 29v19c0 5 3 9 8 10l7 1V45h12v14l7-1c5-1 8-5 8-10V29C53 15 45 5 32 5Z" +
      "M15 27h34v5H15zM21 37h2.5v5H21zM26.5 37H29v5h-2.5zM35 37h2.5v5H35zM40.5 37H43v5h-2.5z",
    light: "M30.6 5.2h2.8V26h-2.8z",
    detail: "M11 40h7M46 40h7",
  },
  body: {
    vb: [64, 96],
    body:
      "M21 8l5-2c2 4 4 6 6 6s4-2 6-6l5 2 12 6c4 3 5 8 4 13l-3 13-8-2v24c0 2-1 4-2 5l4 19c-6 3-12 5-18 5s-12-2-18-5l4-19c-1-1-2-3-2-5V38l-8 2-3-13c-1-5 0-10 4-13z",
    detail: "M26 6c2 6 4 9 6 9s4-3 6-9M32 15v47M17 62h30M24 69l-3 18M40 69l3 18M32 69v21M17 38c5-2 9-1 12 2M47 38c-5-2-9-1-12 2",
  },
  gloves: {
    vb: [64, 64],
    body:
      "M18 60h28l-2-15H20zM20 45l-1-19c0-3 1-4 3-4V12c0-2 1-3 3-3s3 1 3 3v8V8c0-2 1-3 3-3s3 1 3 3v12V9c0-2 1-3 3-3s3 1 3 3v13-8c0-2 1-3 3-3s3 1 3 3v20c0 4-1 8-2 11zM19 30l-7-6c-2-2-4-1-4 1 0 2 1 4 3 6l8 9z",
    detail: "M20 50h24M22 22h18M28 20v4M34 20v4",
  },
  boots: {
    vb: [64, 64],
    body: "M19 4h23v34c0 4 2 6 5 7l9 3c4 1 6 4 6 8v4H17v-9c0-2 1-4 2-6z",
    light: "M18 4h25v6H18z",
    detail: "M17 55h45M21 24h21M21 31h21",
  },
  belt: {
    vb: [96, 48],
    body:
      "M4 17c30 8 58 8 88 0v13c-30 8-58 8-88 0z" +
      "M37 12h22v27H37zM42 17v17h12V17z" +
      "M13 28h11v13c0 2-1 3-3 3h-5c-2 0-3-1-3-3zM72 28h11v13c0 2-1 3-3 3h-5c-2 0-3-1-3-3z",
    detail: "M48 17v17",
  },
  ring: {
    vb: [64, 64],
    body: "M32 20a18 18 0 1 0 .01 0zM32 26a12 12 0 1 1-.01 0z",
    light: "M32 6l8 10-8 10-8-10z",
  },
  amulet: {
    vb: [64, 64],
    body: "M32 28l11 13-11 18-11-18z",
    light: "M32 36a5 5 0 1 0 .01 0z",
    detail: "M13 4c6 16 12 24 19 24S45 20 51 4",
  },
  sword: {
    vb: [64, 128],
    body: "M32 3l4 9v72h-8V12zM13 84h38v7H13zM29 91h6v23h-6zM32 113a6 6 0 1 0 .01 0z",
    detail: "M32 14v68",
  },
  bow: {
    vb: [64, 128],
    body: "M19 4c27 18 34 42 34 60s-7 42-34 60l-3-4c22-16 29-37 29-56S38 24 16 8zM41 52h9v24h-9z",
    detail: "M18 7v114M18 64h34",
  },
  staff: {
    vb: [64, 128],
    body: "M30 26h4v98h-4zM21 22c3 5 7 8 11 8s8-3 11-8l-3 9c-2 3-5 4-8 4s-6-1-8-4zM28 92h8v6h-8z",
    light: "M32 4a10 10 0 1 0 .01 0z",
  },
  spear: {
    vb: [64, 128],
    body: "M32 2l7 20-5 12h-4l-5-12zM30 34h4v90h-4zM27 34h10v4H27z",
    detail: "M32 6v26",
  },
  mace: {
    vb: [64, 128],
    body: "M29 44h6v78h-6zM20 14l12-10 12 10v26l-12 6-12-6zM12 22l8-2v14l-8-2zM52 22l-8-2v14l8-2z",
    detail: "M32 6v38M20 27h24",
  },
  wand: {
    vb: [64, 128],
    body: "M30 36h4v82h-4zM26 112h12v6H26z",
    light: "M32 6l5 10 11 2-8 8 2 11-10-5-10 5 2-11-8-8 11-2z",
  },
  shield: {
    vb: [64, 128],
    body: "M32 22l23 8v32c0 27-11 43-23 52C20 105 9 89 9 62V30z",
    light: "M32 52a9 9 0 1 0 .01 0z",
    detail: "M32 26v84M12 62h40",
  },
  quiver: {
    vb: [64, 128],
    body:
      "M19 34l25-4 6 88-25 4zM23 30l-6-22 4-1 7 21zM31 29l-2-24h4l2 23zM39 28l3-22 4 1-3 21z",
    detail: "M21 46l24-3M24 100l25-3",
  },
  focus: {
    vb: [64, 128],
    body: "M18 44c-6-10-3-20 4-26l3 6c-4 4-5 10-2 16zM46 44c6-10 3-20-4-26l-3 6c4 4 5 10 2 16zM28 74h8l-2 30h-4z",
    light: "M32 26a14 14 0 1 0 .01 0z",
  },
  "flask-life": {
    vb: [32, 64],
    body: "M11 3h10v4h-1v10c6 3 9 9 9 16v22c0 3-2 6-5 6H8c-3 0-5-3-5-6V33c0-7 3-13 9-16V7h-1z",
    light: "M4 36h24v19c0 3-2 5-5 5H9c-3 0-5-2-5-5z",
  },
  "flask-mana": {
    vb: [32, 64],
    body: "M11 3h10v4h-1v13h3v38c0 2-1 3-3 3h-8c-2 0-3-1-3-3V20h3V7h-1z",
    light: "M10 30h12v27c0 1-1 2-2 2h-8c-1 0-2-1-2-2z",
  },
  charm: {
    vb: [64, 64],
    body: "M32 6l22 13v26L32 58 10 45V19z",
    light: "M32 20l10 12-10 12-10-12z",
  },
};

/** Picks a weapon silhouette from PoB's item type and base name. */
export function weaponKind(type = "", base = ""): SilhouetteKind {
  const s = `${type} ${base}`.toLowerCase();
  if (s.includes("quiver")) return "quiver";
  if (s.includes("shield") || s.includes("buckler")) return "shield";
  if (s.includes("focus")) return "focus";
  if (s.includes("bow")) return "bow";
  if (s.includes("spear")) return "spear";
  if (s.includes("staff")) return "staff";
  if (s.includes("wand") || s.includes("sceptre")) return "wand";
  if (s.includes("mace") || s.includes("hammer") || s.includes("maul") || s.includes("flail")) return "mace";
  return "sword";
}

/**
 * A slot silhouette. Empty slots are an engraved ghost; equipped items are lit in the item's
 * rarity colour with a soft glow.
 */
export function Silhouette({
  kind, tone, empty, className,
}: { kind: SilhouetteKind; tone?: string; empty?: boolean; className?: string }) {
  const id = useId().replace(/:/g, "");
  const s = SHAPES[kind];
  const [w, h] = s.vb;
  const color = tone ?? "#c8a560";
  return (
    <svg viewBox={`0 0 ${w} ${h}`} className={className} aria-hidden="true" preserveAspectRatio="xMidYMid meet">
      <defs>
        <linearGradient id={`g${id}`} x1="0" y1="0" x2="0.35" y2="1">
          <stop offset="0" stopColor={color} stopOpacity={empty ? 0.10 : 0.95} />
          <stop offset="0.55" stopColor={color} stopOpacity={empty ? 0.05 : 0.55} />
          <stop offset="1" stopColor={color} stopOpacity={empty ? 0.02 : 0.22} />
        </linearGradient>
        <filter id={`f${id}`} x="-30%" y="-30%" width="160%" height="160%">
          <feGaussianBlur stdDeviation={w / 22} result="b" />
          <feMerge>
            <feMergeNode in="b" />
            <feMergeNode in="SourceGraphic" />
          </feMerge>
        </filter>
      </defs>
      <g filter={empty ? undefined : `url(#f${id})`}>
        <path d={s.body} fill="#0a0807" fillRule="evenodd" />
        <path d={s.body} fill={`url(#g${id})`} fillRule="evenodd"
          stroke={color} strokeOpacity={empty ? 0.16 : 0.75} strokeWidth={w / 64} />
        {s.light && (
          <path d={s.light} fill={color} fillOpacity={empty ? 0.07 : 0.9}
            stroke={color} strokeOpacity={empty ? 0.14 : 1} strokeWidth={w / 80} />
        )}
        {s.detail && (
          <path d={s.detail} fill="none" stroke={empty ? color : "#0a0807"}
            strokeOpacity={empty ? 0.10 : 0.55} strokeWidth={w / 50} strokeLinecap="round" />
        )}
      </g>
    </svg>
  );
}

/* ------------------------------------------------------------------ */
/* Small glyphs (24×24, drawn with currentColor)                        */
/* ------------------------------------------------------------------ */

function G({ children, className, title }: { children: ReactNode; className?: string; title?: string }) {
  return (
    <svg viewBox="0 0 24 24" className={`glyph ${className ?? ""}`} aria-hidden={title ? undefined : true} role={title ? "img" : undefined}>
      {title && <title>{title}</title>}
      {children}
    </svg>
  );
}

export const Glyph = {
  Life: (p: { className?: string }) => (
    <G {...p}><path d="M12 21s-8-5.2-8-11a4.6 4.6 0 0 1 8-3.1A4.6 4.6 0 0 1 20 10c0 5.8-8 11-8 11z" fill="currentColor" /></G>
  ),
  Es: (p: { className?: string }) => (
    <G {...p}><path d="M12 2l7 7-7 13-7-13z" fill="currentColor" opacity=".35" /><path d="M12 2l7 7-7 13-7-13zM5 9h14M12 2l-3 7 3 13 3-13z" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinejoin="round" /></G>
  ),
  Dps: (p: { className?: string }) => (
    <G {...p}><path d="M4 3l9 9M3 4l1-1 3 .5M20 3l-9 9M21 4l-1-1-3 .5M8 13l-4 4 3 3 4-4M16 13l4 4-3 3-4-4M5 18l-2 3M19 18l2 3" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" /></G>
  ),
  Ehp: (p: { className?: string }) => (
    <G {...p}><path d="M12 2l8 3v6c0 5.5-3.5 9.5-8 11-4.5-1.5-8-5.5-8-11V5z" fill="currentColor" opacity=".3" /><path d="M12 2l8 3v6c0 5.5-3.5 9.5-8 11-4.5-1.5-8-5.5-8-11V5zM12 2v20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" /></G>
  ),
  Fire: (p: { className?: string }) => (
    <G {...p}><path d="M12 22c-4 0-7-2.8-7-6.8 0-3.4 2.4-5.4 3.6-8.2.4 1.6 1.2 2.6 2.2 3.2C11 6.6 12.6 4 15 2c-.4 3 1 5 2.6 7.2C18.8 11 19 12.6 19 15.2 19 19.2 16 22 12 22z" fill="currentColor" /><path d="M12 22c-1.8 0-3-1.3-3-3 0-1.8 1.4-2.8 2-4.4.8 1.2 1.4 1.4 2.2 1.6.2-.9.4-1.6.9-2.2.6 1.4 1 2.6 1 4C15.1 20.7 13.8 22 12 22z" fill="#1a0d08" opacity=".55" /></G>
  ),
  Cold: (p: { className?: string }) => (
    <G {...p}><path d="M12 2v20M3.3 7l17.4 10M3.3 17L20.7 7M9 3.5l3 2.5 3-2.5M9 20.5l3-2.5 3 2.5M3 10.5l3.6-.6L5.4 6.4M21 13.5l-3.6.6 1.2 3.5M3 13.5l3.6.6-1.2 3.5M21 10.5l-3.6-.6 1.2-3.5" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" /></G>
  ),
  Lightning: (p: { className?: string }) => (
    <G {...p}><path d="M14 2L5 13.5h6L9.5 22 19 10h-6.2z" fill="currentColor" /></G>
  ),
  Chaos: (p: { className?: string }) => (
    <G {...p}><path d="M12 12m-9 0a9 9 0 1 0 18 0a9 9 0 1 0-18 0M12 12c0-3 2.4-5.4 5.4-5.4M12 12c3 0 5.4 2.4 5.4 5.4M12 12c0 3-2.4 5.4-5.4 5.4M12 12c-3 0-5.4-2.4-5.4-5.4" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></G>
  ),
  Warning: (p: { className?: string }) => (
    <G {...p}><path d="M12 3l10 18H2z" fill="currentColor" opacity=".25" /><path d="M12 3l10 18H2zM12 10v5M12 17.5v.5" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" /></G>
  ),
  External: (p: { className?: string }) => (
    <G {...p}><path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" /></G>
  ),
  Hourglass: (p: { className?: string }) => (
    <G {...p}><path d="M6 2h12M6 22h12M7 2c0 6 10 6 10 10S7 16 7 22M17 2c0 6-10 6-10 10s10 4 10 10" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /><path d="M9 20h6l-3-3z" fill="currentColor" /></G>
  ),
  Rune: (p: { className?: string }) => (
    <G {...p}><path d="M12 2l3 7 7 3-7 3-3 7-3-7-7-3 7-3z" fill="currentColor" /></G>
  ),
  Scroll: (p: { className?: string }) => (
    <G {...p}><path d="M6 4h11a2 2 0 0 1 2 2v12a2 2 0 0 0 2 2H8a2 2 0 0 1-2-2zM6 4a2 2 0 0 0-2 2v2h2M10 9h6M10 12.5h6M10 16h4" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" /></G>
  ),
  Key: (p: { className?: string }) => (
    <G {...p}><path d="M14.5 9.5a5 5 0 1 0 0 .01M11 13l-8 8M6 18l2 2M8.5 15.5l2 2" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" /></G>
  ),
  Eye: (p: { className?: string }) => (
    <G {...p}><path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z" fill="none" stroke="currentColor" strokeWidth="1.6" /><circle cx="12" cy="12" r="3.2" fill="currentColor" /></G>
  ),
  Close: (p: { className?: string }) => (
    <G {...p}><path d="M6 6l12 12M18 6L6 18" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" /></G>
  ),
};

/* ------------------------------------------------------------------ */
/* Currency orbs: a generic glass orb tinted per currency               */
/* ------------------------------------------------------------------ */

const ORB_TINT: Record<string, [string, string]> = {
  exalted: ["#f4ecd8", "#8a7a55"],
  divine: ["#fff3c4", "#b08a2e"],
  chaos: ["#ffcf8a", "#9a4a17"],
  regal: ["#c9d8ff", "#3f56a3"],
  alch: ["#ffe29a", "#a87b1a"],
  aug: ["#cfe8ff", "#3c6ea8"],
  transmute: ["#d9e4ff", "#4f63a0"],
  vaal: ["#ff9c8a", "#8c1c13"],
  annul: ["#e6e6f0", "#5a5a70"],
  mirror: ["#e6fbff", "#4d9ab3"],
  essence: ["#f0c8ff", "#6a2a8c"],
  omen: ["#b8fff0", "#1f6b62"],
};

export function CurrencyOrb({ currency, className }: { currency: string; className?: string }) {
  const id = useId().replace(/:/g, "");
  const [hi, lo] = ORB_TINT[currency] ?? ["#e8dcc0", "#6b5d40"];
  return (
    <svg viewBox="0 0 24 24" className={`orb-icon ${className ?? ""}`} aria-hidden="true">
      <defs>
        <radialGradient id={`o${id}`} cx="0.38" cy="0.32" r="0.75">
          <stop offset="0" stopColor="#fff" stopOpacity=".95" />
          <stop offset="0.22" stopColor={hi} />
          <stop offset="1" stopColor={lo} />
        </radialGradient>
      </defs>
      <circle cx="12" cy="12" r="9.5" fill={`url(#o${id})`} stroke="#120e09" strokeWidth="1" />
      <path d="M7 15.5c2.6 2 7.4 2 10 0" fill="none" stroke="#fff" strokeOpacity=".35" strokeWidth="1" strokeLinecap="round" />
    </svg>
  );
}

/* ------------------------------------------------------------------ */
/* Logo: an all-seeing eye inside a ring of runes                        */
/* ------------------------------------------------------------------ */

export function Sigil({ className }: { className?: string }) {
  const id = useId().replace(/:/g, "");
  const ticks = Array.from({ length: 24 }, (_, i) => i * 15);
  return (
    <svg viewBox="0 0 64 64" className={className} aria-hidden="true">
      <defs>
        <linearGradient id={`s${id}`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#f6e3a8" />
          <stop offset="0.5" stopColor="#c8a560" />
          <stop offset="1" stopColor="#6e5428" />
        </linearGradient>
        <radialGradient id={`i${id}`} cx="0.5" cy="0.5" r="0.5">
          <stop offset="0" stopColor="#ffe9a8" />
          <stop offset="0.45" stopColor="#e09a3a" />
          <stop offset="1" stopColor="#5a2a0a" />
        </radialGradient>
      </defs>
      <circle cx="32" cy="32" r="29" fill="#0d0a08" stroke={`url(#s${id})`} strokeWidth="2" />
      <circle cx="32" cy="32" r="24" fill="none" stroke={`url(#s${id})`} strokeWidth=".8" opacity=".7" />
      {ticks.map((a) => (
        <line key={a} x1="32" y1="4.5" x2="32" y2={a % 45 === 0 ? 10 : 7.5} stroke="#c8a560" strokeWidth={a % 45 === 0 ? 1.6 : 0.8}
          transform={`rotate(${a} 32 32)`} opacity=".85" />
      ))}
      <path d="M32 14l15 18-15 18-15-18z" fill="none" stroke={`url(#s${id})`} strokeWidth="1.2" opacity=".9" />
      <path d="M13 32s7-10 19-10 19 10 19 10-7 10-19 10-19-10-19-10z" fill="#140f0a" stroke={`url(#s${id})`} strokeWidth="2" />
      <circle cx="32" cy="32" r="7" fill={`url(#i${id})`} />
      <ellipse cx="32" cy="32" rx="1.8" ry="5.4" fill="#120a05" />
      <circle cx="29.6" cy="29.4" r="1.4" fill="#fff" opacity=".85" />
    </svg>
  );
}

/** Filigree corner for ornate frames (top-left orientation; rotate via CSS). */
export function Corner({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 40 40" className={className} aria-hidden="true">
      <path d="M2 38V10l8-8h28" fill="none" stroke="currentColor" strokeWidth="2" />
      <path d="M6 34V12l6-6h22" fill="none" stroke="currentColor" strokeWidth=".8" opacity=".6" />
      <path d="M2 10l6 0 0-6M10 2c0 6 2 8 8 8M2 18c4 0 6 2 6 6" fill="none" stroke="currentColor" strokeWidth="1" opacity=".8" />
      <path d="M8 8l4 4M5 5l2 2" stroke="currentColor" strokeWidth="1.2" />
      <circle cx="12.5" cy="12.5" r="2" fill="currentColor" />
    </svg>
  );
}
