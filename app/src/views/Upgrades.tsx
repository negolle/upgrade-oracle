import { openUrl } from "@tauri-apps/plugin-opener";
import type { Upgrade } from "../lib/types";
import { CURRENCY_LABELS, SLOT_LABELS } from "../lib/format";
import { RARITY_COLOR, parseItemText } from "../lib/item";
import { currencyArt, useArt } from "../lib/art";
import { Glyph, Silhouette, weaponKind, type SilhouetteKind } from "../ui/icons";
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

const ROMAN = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII"];

type Gain = { key: string; value: string; label: string; good: boolean; cls: string };

function gains(u: Upgrade): Gain[] {
  const out: Gain[] = [];
  const sg = (v: number, d = 0, suf = "") => `${v > 0 ? "+" : "−"}${Math.abs(v).toFixed(d).replace(".", ",")}${suf}`;
  const add = (key: string, v: number, min: number, d: number, suf: string, label: string, cls = key) => {
    if (Math.abs(v) >= min) out.push({ key, value: sg(v, d, suf), label, good: v > 0, cls });
  };
  add("dps", u.dpsPct, 0.1, 1, "%", "DPS");
  add("life", u.life, 1, 0, "", "vida");
  add("es", u.energyShield, 1, 0, "", "escudo de energia");
  add("ehp", u.ehpPct, 0.1, 1, "%", "vida efetiva");
  add("fire", u.fireRes, 1, 0, "%", "res. fogo");
  add("cold", u.coldRes, 1, 0, "%", "res. frio");
  add("lightning", u.lightningRes, 1, 0, "%", "res. raio");
  add("chaos", u.chaosRes, 1, 0, "%", "res. caos");
  return out;
}

export function UpgradeList({
  upgrades, best, filter, setFilter, slots, liveRates,
}: {
  liveRates?: boolean;
  upgrades: Upgrade[];
  best: number;
  filter: string;
  setFilter: (s: string) => void;
  slots: string[];
}) {
  return (
    <section className="upgrades panel">
      <header className="panel-head">
        <h3>Melhores upgrades</h3>
        <span className="muted">ordenados por custo-benefício</span>
      </header>
      <nav className="subtabs" role="tablist">
        <button role="tab" aria-selected={filter === "all"} className={filter === "all" ? "on" : ""} onClick={() => setFilter("all")}>
          Todos
        </button>
        {slots.map((s) => (
          <button key={s} role="tab" aria-selected={filter === s} className={filter === s ? "on" : ""} onClick={() => setFilter(s)}>
            {SLOT_LABELS[s] ?? s}
          </button>
        ))}
      </nav>
      <ol className="results">
        {upgrades.map((u, i) => (
          <UpgradeRow key={`${u.tradeUrl}-${i}`} u={u} rank={i} best={best} />
        ))}
      </ol>
      <p className="muted small hint">
        Passe o mouse para ver o item inteiro e clique para abrir a busca no trade. Preços convertidos para exalt{" "}
        {liveRates ? "pela cotação do poe.ninja" : "com cotação aproximada"}.
      </p>
    </section>
  );
}

function UpgradeRow({ u, rank, best }: { u: Upgrade; rank: number; best: number }) {
  const parsed = parseItemText(u.itemText, u.name);
  const color = RARITY_COLOR[parsed.rarity];
  const art = useArt({ name: parsed.title, base: parsed.base || u.name, rarity: parsed.rarity });
  const kind = SLOT_KIND[u.slot] ?? weaponKind("", parsed.base || u.name);
  const share = best > 0 ? Math.max(0.03, Math.min(1, u.score / best)) : 0;
  const cur = CURRENCY_LABELS[u.priceCurrency] ?? u.priceCurrency;
  const curArt = currencyArt(u.priceCurrency);
  const amount = Number.isInteger(u.priceAmount) ? u.priceAmount : u.priceAmount.toFixed(1).replace(".", ",");
  const tip = useTooltip(() => <ItemCard raw={u.itemText} name={u.name} footer={<span className="tip-hint">Clique para abrir a busca no trade</span>} />);
  const top = rank === 0;
  return (
    <li
      className={`up r-${parsed.rarity} ${top ? "top" : ""}`}
      style={{ "--rc": color } as React.CSSProperties}
      onClick={() => openUrl(u.tradeUrl)}
      tabIndex={0}
      onKeyDown={(e) => e.key === "Enter" && openUrl(u.tradeUrl)}
      {...tip}
    >
      <span className="rank">{ROMAN[rank] ?? rank + 1}</span>
      <span className="up-art">
        {art ? <img src={art} alt="" draggable={false} /> : <Silhouette kind={kind} empty />}
      </span>
      <span className="up-id">
        <span className="up-slot">
          {SLOT_LABELS[u.slot] ?? u.slot}
          {top && <em className="crown">Melhor custo-benefício</em>}
        </span>
        <span className="up-name">{parsed.title || u.name}</span>
        {parsed.base && <span className="up-base">{parsed.base}</span>}
      </span>
      <span className="up-gains">
        {gains(u).map((g) => (
          <span key={g.key} className={`gain ${g.cls} ${g.good ? "good" : "bad"}`}>
            <b>{g.value}</b> {g.label}
          </span>
        ))}
        {u.warnings.length > 0 && (
          <span className="up-warn"><Glyph.Warning />{u.warnings.join(" · ")}</span>
        )}
      </span>
      <span className="up-price">
        <span className="pv">
          <b>{amount}</b>
          {curArt ? <img className="cur" src={curArt} alt="" /> : null}
          <span className="pc">{cur}</span>
        </span>
        <span className="value" title="Custo-benefício em relação ao melhor da lista">
          <i style={{ width: `${share * 100}%` }} />
        </span>
        <span className="open"><Glyph.External /> abrir no trade</span>
      </span>
    </li>
  );
}
