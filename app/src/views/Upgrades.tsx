import { openUrl } from "@tauri-apps/plugin-opener";
import type { Upgrade } from "../lib/types";
import { CURRENCY_LABELS, SLOT_LABELS } from "../lib/format";
import { RARITY_COLOR, parseItemText, type Rarity } from "../lib/item";
import { CurrencyOrb, Glyph, Silhouette, weaponKind, type SilhouetteKind } from "../ui/icons";
import { ItemCard, useTooltip } from "../ui/Tooltip";

const SLOT_KIND: Record<string, SilhouetteKind> = {
  Helmet: "helmet",
  "Body Armour": "body",
  Gloves: "gloves",
  Boots: "boots",
  Belt: "belt",
  Amulet: "amulet",
  "Ring 1": "ring",
  "Ring 2": "ring",
};

const ROMAN = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"];

type Chip = { key: string; text: string; good: boolean; icon?: React.ReactNode; cls: string };

function chips(u: Upgrade): Chip[] {
  const out: Chip[] = [];
  const sg = (v: number, d = 0, suf = "") => `${v > 0 ? "+" : ""}${v.toFixed(d)}${suf}`;
  if (Math.abs(u.dpsPct) >= 0.1) out.push({ key: "dps", text: `${sg(u.dpsPct, 1, "%")} DPS`, good: u.dpsPct > 0, icon: <Glyph.Dps />, cls: "dps" });
  if (Math.abs(u.life) >= 1) out.push({ key: "life", text: `${sg(u.life)} vida`, good: u.life > 0, icon: <Glyph.Life />, cls: "life" });
  if (Math.abs(u.energyShield) >= 1) out.push({ key: "es", text: `${sg(u.energyShield)} ES`, good: u.energyShield > 0, icon: <Glyph.Es />, cls: "es" });
  if (Math.abs(u.ehpPct) >= 0.1) out.push({ key: "ehp", text: `${sg(u.ehpPct, 1, "%")} EHP`, good: u.ehpPct > 0, icon: <Glyph.Ehp />, cls: "ehp" });
  const res: [number, string, string, React.ReactNode][] = [
    [u.fireRes, "fogo", "fire", <Glyph.Fire />],
    [u.coldRes, "frio", "cold", <Glyph.Cold />],
    [u.lightningRes, "raio", "lightning", <Glyph.Lightning />],
    [u.chaosRes, "caos", "chaos", <Glyph.Chaos />],
  ];
  for (const [v, label, cls, icon] of res)
    if (Math.abs(v) >= 1) out.push({ key: cls, text: `${sg(v, 0, "%")} ${label}`, good: v > 0, icon, cls });
  return out;
}

export function UpgradeList({
  upgrades, best, filter, setFilter, slots,
}: {
  upgrades: Upgrade[];
  best: number;
  filter: string;
  setFilter: (s: string) => void;
  slots: string[];
}) {
  return (
    <section className="upgrades frame">
      <div className="section-head">
        <h3>Melhores upgrades <span className="muted">por custo-benefício</span></h3>
      </div>
      <div className="filter-chips" role="tablist">
        <button role="tab" aria-selected={filter === "all"} className={filter === "all" ? "on" : ""} onClick={() => setFilter("all")}>
          Todos
        </button>
        {slots.map((s) => (
          <button key={s} role="tab" aria-selected={filter === s} className={filter === s ? "on" : ""} onClick={() => setFilter(s)}>
            <Silhouette kind={SLOT_KIND[s] ?? weaponKind("", s === "Weapon 2" ? "shield" : "")} className="chip-art" />
            {SLOT_LABELS[s] ?? s}
          </button>
        ))}
      </div>
      <ol className="results">
        {upgrades.map((u, i) => (
          <UpgradeRow key={`${u.tradeUrl}-${i}`} u={u} rank={i} best={best} />
        ))}
      </ol>
      <p className="muted small hint">
        Passe o mouse para ver o item inteiro. Clique para abrir a busca no trade. Preços convertidos para exalt com cotação aproximada.
      </p>
    </section>
  );
}

function UpgradeRow({ u, rank, best }: { u: Upgrade; rank: number; best: number }) {
  const parsed = parseItemText(u.itemText, u.name);
  const rarity: Rarity = parsed.rarity;
  const color = RARITY_COLOR[rarity];
  const kind = SLOT_KIND[u.slot] ?? weaponKind("", parsed.base || u.name);
  const share = best > 0 ? Math.max(0.04, Math.min(1, u.score / best)) : 0;
  const cur = CURRENCY_LABELS[u.priceCurrency] ?? u.priceCurrency;
  const amount = Number.isInteger(u.priceAmount) ? u.priceAmount : u.priceAmount.toFixed(1);
  const tip = useTooltip(() => <ItemCard raw={u.itemText} name={u.name} footer={<span className="tip-hint">Clique para abrir a busca no trade</span>} />);
  const top = rank === 0;
  return (
    <li
      className={`up ${top ? "top" : ""}`}
      style={{ "--rc": color } as React.CSSProperties}
      onClick={() => openUrl(u.tradeUrl)}
      tabIndex={0}
      onKeyDown={(e) => e.key === "Enter" && openUrl(u.tradeUrl)}
      {...tip}
    >
      {top && <em className="crown">Melhor custo-benefício</em>}
      <span className="rank">{ROMAN[rank] ?? rank + 1}</span>
      <span className="up-art"><Silhouette kind={kind} tone={color} /></span>
      <span className="up-id">
        <span className="up-slot">{SLOT_LABELS[u.slot] ?? u.slot}</span>
        <span className="up-name">{parsed.title || u.name}</span>
        {parsed.base && <span className="up-base">{parsed.base}</span>}
      </span>
      <span className="up-gains">
        {chips(u).map((c) => (
          <span key={c.key} className={`chip ${c.cls} ${c.good ? "good" : "bad"}`}>{c.icon}{c.text}</span>
        ))}
        {u.warnings.length > 0 && (
          <span className="up-warn"><Glyph.Warning />{u.warnings.join(" · ")}</span>
        )}
      </span>
      <span className="up-price">
        <span className="pv">
          <b>{amount}</b>
          <CurrencyOrb currency={u.priceCurrency} />
          <span className="pc">{cur}</span>
        </span>
        <span className="value" title="Custo-benefício relativo ao melhor da lista">
          <i style={{ width: `${share * 100}%` }} />
        </span>
        <span className="open"><Glyph.External /> trade</span>
      </span>
    </li>
  );
}
