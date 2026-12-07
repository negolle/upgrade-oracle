import type { EquippedItem } from "../lib/types";
import { SLOT_LABELS } from "../lib/format";
import { RARITY_COLOR, rarityOf, splitName } from "../lib/item";
import { Corner, Silhouette, weaponKind, type SilhouetteKind } from "../ui/icons";
import { ItemCard, useTooltip } from "../ui/Tooltip";
import { useArt } from "../lib/art";

export type SlotState = "idle" | "queued" | "running" | "done" | "error";

interface Cell {
  slot: string;
  col: number;
  row: number;
  w: number;
  h: number;
  kind: SilhouetteKind;
}

// An 8×8 grid of inventory units, laid out like a character's equipment screen.
const CELLS: Cell[] = [
  { slot: "Weapon 1", col: 1, row: 1, w: 2, h: 4, kind: "sword" },
  { slot: "Helmet", col: 4, row: 1, w: 2, h: 2, kind: "helmet" },
  { slot: "Weapon 2", col: 7, row: 1, w: 2, h: 4, kind: "shield" },
  { slot: "Body Armour", col: 4, row: 3, w: 2, h: 3, kind: "body" },
  { slot: "Amulet", col: 6, row: 3, w: 1, h: 1, kind: "amulet" },
  { slot: "Ring 1", col: 3, row: 4, w: 1, h: 1, kind: "ring" },
  { slot: "Ring 2", col: 6, row: 4, w: 1, h: 1, kind: "ring" },
  { slot: "Gloves", col: 2, row: 5, w: 2, h: 2, kind: "gloves" },
  { slot: "Belt", col: 4, row: 6, w: 2, h: 1, kind: "belt" },
  { slot: "Boots", col: 6, row: 5, w: 2, h: 2, kind: "boots" },
  { slot: "Flask 1", col: 2, row: 7, w: 1, h: 2, kind: "flask-life" },
  { slot: "Flask 2", col: 7, row: 7, w: 1, h: 2, kind: "flask-mana" },
];
const CHARMS = ["Charm 1", "Charm 2", "Charm 3"];

const EXTRA_LABELS: Record<string, string> = {
  "Flask 1": "Frasco de vida",
  "Flask 2": "Frasco de mana",
  "Charm 1": "Talismã",
  "Charm 2": "Talismã",
  "Charm 3": "Talismã",
};

export interface DollProps {
  items: EquippedItem[];
  selected: string[];
  searchable: string[];
  status: Record<string, { state: SlotState; message: string }>;
  found: Record<string, number>;
  locked: boolean;
  focus: string;
  onToggle: (slot: string) => void;
  onFocus: (slot: string) => void;
}

export function PaperDoll(p: DollProps) {
  const bySlot = new Map(p.items.map((i) => [i.slot, i]));
  return (
    <div className="doll panel">
      <div className="plaque"><span>Equipamento</span></div>
      <div className="doll-stage">
        <Cathedral />
        <div className="doll-grid">
          {CELLS.map((c) => (
            <SlotCell key={c.slot} cell={c} item={bySlot.get(c.slot)} {...p} />
          ))}
          <div className="charm-row">
            {CHARMS.map((s) => (
              <SlotCell key={s} cell={{ slot: s, col: 0, row: 0, w: 1, h: 1, kind: "charm" }} item={bySlot.get(s)} {...p} />
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}

function SlotCell({ cell, item, selected, searchable: slots, status, found, locked, focus, onToggle, onFocus }: { cell: Cell; item?: EquippedItem } & DollProps) {
  const searchable = slots.includes(cell.slot);
  const isSel = searchable && selected.includes(cell.slot);
  const st = status[cell.slot];
  const count = found[cell.slot] ?? 0;
  const rarity = rarityOf(item?.rarity);
  const tone = item ? RARITY_COLOR[rarity] : undefined;
  const kind = cell.kind === "sword" || cell.kind === "shield"
    ? (item ? weaponKind(item.type, item.base) : cell.kind)
    : cell.kind;
  const label = SLOT_LABELS[cell.slot] ?? EXTRA_LABELS[cell.slot] ?? cell.slot;
  const [title] = item ? splitName(item.name, item.base) : [""];
  const art = useArt({ name: title, base: item?.base, rarity });

  const tip = useTooltip(() =>
    item ? (
      <ItemCard raw={item.raw} name={item.name} rarity={item.rarity}
        footer={
          searchable ? (
            <span className="tip-hint">
              {isSel ? "Incluído na busca" : "Fora da busca"} · clique para {isSel ? "tirar" : "incluir"}
              {count > 0 ? ` · ${count} upgrade${count > 1 ? "s" : ""}` : ""}
            </span>
          ) : <span className="tip-hint">Este espaço ainda não é pesquisado no trade</span>
        }
      />
    ) : (
      <div className="tip-empty">{label} · vazio{searchable && (isSel ? " · clique para tirar" : " · clique para incluir")}</div>
    ),
  );

  const cls = [
    "slot-cell",
    `w${cell.w}h${cell.h}`,
    item ? `has r-${rarity}` : "empty",
    searchable ? "searchable" : "fixed",
    isSel ? "selected" : "",
    st ? `st-${st.state}` : "",
    focus === cell.slot ? "focused" : "",
  ].join(" ");

  return (
    <button
      type="button"
      className={cls}
      style={cell.col ? { gridColumn: `${cell.col} / span ${cell.w}`, gridRow: `${cell.row} / span ${cell.h}`, "--rc": tone } as React.CSSProperties : { "--rc": tone } as React.CSSProperties}
      aria-disabled={!searchable || locked}
      aria-pressed={searchable ? isSel : undefined}
      aria-label={`${label}${item ? `: ${item.name}` : ""}`}
      onClick={() => !locked && onToggle(cell.slot)}
      {...tip}
    >
      <span className="slot-inner">
        {art ? (
          <img className="slot-img" src={art} alt="" draggable={false} />
        ) : (
          <Silhouette kind={kind} empty className="slot-art" />
        )}
      </span>
      {st?.state === "running" && <span className="scan" aria-hidden="true" />}
      {count > 0 && (
        <span
          className={`found-badge ${focus === cell.slot ? "on" : ""}`}
          role="link"
          title={`Ver ${count} upgrade${count > 1 ? "s" : ""} deste espaço`}
          onClick={(e) => {
            e.stopPropagation();
            onFocus(focus === cell.slot ? "all" : cell.slot);
          }}
        >
          {count}
        </span>
      )}
      {st?.state === "error" && <span className="found-badge err" title={st.message}>!</span>}
    </button>
  );
}

export function FrameCorners() {
  return (
    <>
      <Corner className="corner tl" />
      <Corner className="corner tr" />
      <Corner className="corner bl" />
      <Corner className="corner br" />
    </>
  );
}

/** Faint gothic tracery behind the equipment grid: arches, a rose window and columns. */
function Cathedral() {
  const petals = Array.from({ length: 12 }, (_, i) => i * 30);
  return (
    <svg className="cathedral" viewBox="0 0 400 420" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      <g fill="none" stroke="currentColor">
        <path d="M40 420V170C40 80 120 20 200 8c80 12 160 72 160 162v250" strokeWidth="2" />
        <path d="M62 420V176C62 98 128 44 200 32c72 12 138 66 138 144v244" strokeWidth=".8" />
        <circle cx="200" cy="120" r="62" strokeWidth="1.4" />
        <circle cx="200" cy="120" r="48" strokeWidth=".7" />
        <circle cx="200" cy="120" r="14" strokeWidth="1" />
        {petals.map((a) => (
          <g key={a} transform={`rotate(${a} 200 120)`}>
            <path d="M200 106c-9-12-9-30 0-40 9 10 9 28 0 40z" strokeWidth=".8" />
            <line x1="200" y1="58" x2="200" y2="72" strokeWidth=".6" />
          </g>
        ))}
        <path d="M100 420V260c0-40 20-70 50-80M300 420V260c0-40-20-70-50-80" strokeWidth=".8" />
        <path d="M150 420V300c0-30 22-52 50-56 28 4 50 26 50 56v120" strokeWidth=".8" />
        {[20, 380].map((x) => (
          <g key={x}>
            <rect x={x - 8} y="150" width="16" height="270" strokeWidth=".8" />
            <path d={`M${x - 12} 150h24M${x - 12} 146h24l-4-10h-16z`} strokeWidth=".8" />
          </g>
        ))}
      </g>
    </svg>
  );
}
