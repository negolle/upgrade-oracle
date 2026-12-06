import { openUrl } from "@tauri-apps/plugin-opener";
import { invoke } from "@tauri-apps/api/core";
import { shortfalls, type Wallet } from "../lib/wallet";
import type { Trend } from "../lib/history";
import { useEffect, useMemo, useRef, useState } from "react";
import type { Upgrade } from "../lib/types";
import type { Plan, Ranked, SortMode, Targets } from "../lib/rank";
import { validatePurchase, type PurchaseSim, type PurchaseValidation } from "../lib/purchasePlan";
import { CURRENCY_LABELS, SLOT_LABELS, fmtNum } from "../lib/format";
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
const NO_GOALS: Targets = { life: 0, energyShield: 0, chaosRes: 0 };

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

const SORTS: { id: SortMode; label: string; title: string }[] = [
  { id: "value", label: "Custo-benefício", title: "Ganho ÷ (preço + custo fixo de 10% do orçamento por compra)" },
  { id: "gain", label: "Maior ganho", title: "O maior ganho primeiro, qualquer preço dentro do orçamento" },
  { id: "price", label: "Menor preço", title: "O mais barato primeiro" },
];

const TIER_LABEL: Record<Upgrade["tier"], string | null> = { cheap: null, strong: "forte", top: "excelente" };

/** "0,4", "12", "1,25" */
export function fmtDiv(div: number, divineEx: number) {
  return div >= 1 ? `${fmtNum(div)} div` : `${fmtNum(div * divineEx, 0)} ex`;
}

export function UpgradeList({
  upgrades, filter, setFilter, slots, liveRates, sort, setSort, plan, budgetDiv, planBudget, wallet, minGain, divineEx, weights, goals, simulationPaused, trends,
}: {
  trends: Trend[];
  planBudget: number;
  wallet: Wallet | null;
  liveRates?: boolean;
  weights: { dps: number; ehp: number };
  goals?: Targets;
  simulationPaused: boolean;
  upgrades: Ranked[];
  filter: string;
  setFilter: (s: string) => void;
  slots: string[];
  sort: SortMode;
  setSort: (s: SortMode) => void;
  plan: Plan | null;
  budgetDiv: number;
  minGain: number;
  divineEx: number;
}) {
  const [showHidden, setShowHidden] = useState(false);
  const visible = upgrades.filter((u) => !u.hidden);
  const hidden = upgrades.filter((u) => u.hidden);
  const bestValue = Math.max(0, ...visible.map((u) => u.value));
  // Badges only go to items that work as they are: one that breaks an attribute requirement needs another change first.
  const usable = visible.filter((u) => !u.unusable);
  const topValue = usable.reduce<Ranked | null>((a, u) => (!a || u.value > a.value ? u : a), null);
  const topGain = usable.reduce<Ranked | null>((a, u) => (!a || u.gain > a.gain ? u : a), null);
  const count = (h: string) => hidden.filter((u) => u.hidden === h).length;
  const reasons = [
    count("small") && `${count("small")} com ganho abaixo de ${fmtNum(minGain)}%`,
    count("dominated") && `${count("dominated")} superados por um mais barato e melhor`,
    count("budget") && `${count("budget")} acima do orçamento`,
    count("otherRing") && `${count("otherRing")} já listados no outro anel`,
    count("target") && `${count("target")} abaixo das suas metas de defesa`,
  ].filter(Boolean);
  return (
    <section className="upgrades panel">
      <header className="panel-head">
        <h3>Melhores upgrades</h3>
        <nav className="sort-modes" role="tablist" aria-label="Ordenar por">
          {SORTS.map((m) => (
            <button key={m.id} role="tab" title={m.title} aria-selected={sort === m.id} className={sort === m.id ? "on" : ""} onClick={() => setSort(m.id)}>
              {m.label}
            </button>
          ))}
        </nav>
      </header>
      {plan && plan.picks.length > 0 && (
        <PlanCard plan={plan} budgetDiv={planBudget} divineEx={divineEx} weights={weights} wallet={wallet} goals={goals ?? NO_GOALS} paused={simulationPaused} />
      )}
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
      <PriceTrends trends={trends.filter((t) => filter === "all" || t.slot === filter)} divineEx={divineEx} />
      {visible.length === 0 && (
        <p className="muted small empty-list">
          Nenhum anúncio ganha pelo menos {fmtNum(minGain)}% dentro do orçamento. Baixe o ganho mínimo ou aumente o orçamento.
        </p>
      )}
      <ol className="results">
        {visible.map((u, i) => (
          <UpgradeRow
            key={`${u.slot}-${u.listingId}-${i}`}
            u={u}
            rank={i}
            share={bestValue > 0 ? u.value / bestValue : 0}
            badge={u === topValue ? "Melhor custo-benefício" : u === topGain ? "Maior ganho" : null}
            divineEx={divineEx}
          />
        ))}
      </ol>
      {hidden.length > 0 && (
        <div className="hidden-ups">
          <button className="link" onClick={() => setShowHidden((v) => !v)}>
            {showHidden ? "Esconder" : "Mostrar"} {hidden.length} fora da lista
          </button>
          <span className="muted small">{reasons.join(" · ")}</span>
          {showHidden && (
            <ol className="results dim">
              {hidden.map((u, i) => (
                <UpgradeRow key={`h-${u.slot}-${u.listingId}-${i}`} u={u} rank={-1} share={0} badge={null} divineEx={divineEx} why={whyHidden(u, minGain, divineEx)} />
              ))}
            </ol>
          )}
        </div>
      )}
      <p className="muted small hint">
        Ganhos simulados na sua build pelo próprio Path of Building. Custo-benefício = ganho ÷ (preço + {fmtNum(budgetDiv > 0 ? Math.max(0.1, budgetDiv * 0.1) : 1)} div
        por compra), assim um ganho minúsculo quase de graça não passa na frente de um upgrade de verdade. Passe o mouse para ver o item e clique
        para abrir a busca no trade. Preços convertidos {liveRates ? "pela cotação do poe.ninja" : "com cotação aproximada"} (1 div = {Math.round(divineEx)} ex).
      </p>
    </section>
  );
}

/** How the cheapest upgrade of each slot moved since an earlier search. */
function PriceTrends({ trends, divineEx }: { trends: Trend[]; divineEx: number }) {
  const shown = trends.filter((t) => t.cheapestChangePct != null && Math.abs(t.cheapestChangePct) >= 5);
  if (!shown.length) return null;
  const days = (ms: number) => {
    const d = ms / (24 * 3600 * 1000);
    return d >= 1 ? `${Math.round(d)} dia${Math.round(d) > 1 ? "s" : ""}` : `${Math.max(1, Math.round(d * 24))} h`;
  };
  return (
    <ul className="price-trends muted small">
      {shown.map((t) => {
        const c = t.cheapestChangePct ?? 0;
        return (
          <li key={t.slot} className={c < 0 ? "down" : "up"}>
            <b>{SLOT_LABELS[t.slot] ?? t.slot}:</b> o upgrade mais barato {c < 0 ? "caiu" : "subiu"} {fmtNum(Math.abs(c), 0)}% em{" "}
            {days(t.now.at - t.then.at)} ({fmtDiv(t.then.cheapestDiv ?? 0, divineEx)} → {fmtDiv(t.now.cheapestDiv ?? 0, divineEx)})
            {c > 0 ? ". Se precisa, compre logo." : ". Esperar pode compensar."}
          </li>
        );
      })}
    </ul>
  );
}

function whyHidden(u: Ranked, minGain: number, divineEx: number): string {
  switch (u.hidden) {
    case "small":
      return `ganho de ${fmtNum(u.gain, 1)}%, abaixo do mínimo de ${fmtNum(minGain)}%`;
    case "budget":
      return "acima do orçamento";
    case "dominated": {
      const b = u.beatenBy;
      return b
        ? `${parseItemText(b.itemText, b.name).title || b.name} ganha ${fmtNum(b.gain, 1)}% por ${b.priceDiv != null ? fmtDiv(b.priceDiv, divineEx) : "menos"}`
        : "outro item do mesmo espaço é melhor e mais barato";
    }
    case "otherRing": {
      const b = u.beatenBy;
      return b
        ? `o mesmo anúncio está na lista no ${SLOT_LABELS[b.slot] ?? b.slot}, onde ganha ${fmtNum(b.gain, 1)}%`
        : "o mesmo anúncio está na lista no outro anel";
    }
    case "target":
      return `deixa a build abaixo da meta de ${(u.breaksTargets ?? []).join(" e ")} (ou mais longe dela)`;
    default:
      return "";
  }
}

function PlanCard({ plan, budgetDiv, divineEx, weights: { dps, ehp }, wallet, goals, paused }: {
  plan: Plan;
  budgetDiv: number;
  divineEx: number;
  weights: { dps: number; ehp: number };
  wallet: Wallet | null;
  goals: Targets;
  paused: boolean;
}) {
  const [retry, setRetry] = useState(0);
  const request = useMemo(() => paused ? null : { plan, goals, dps, ehp, retry }, [plan, goals, dps, ehp, paused, retry]);
  const [sim, setSim] = useState<{ request: typeof request; outcome: PurchaseValidation } | null>(null);
  const pending = useRef(Promise.resolve());
  useEffect(() => {
    if (!request) return;
    const controller = new AbortController();
    const timer = setTimeout(() => {
      // Deixa a chamada anterior devolver o motor antes de iniciar outra.
      pending.current = pending.current.then(async () => {
        const outcome = await validatePurchase(request.plan, request.goals, (picks) => invoke<PurchaseSim>("simulate_purchase", {
          swaps: picks.map((u) => ({ slot: u.slot, item: u.itemText })),
          dpsWeight: request.dps,
          ehpWeight: request.ehp,
        }), controller.signal);
        if (outcome && !controller.signal.aborted) setSim({ request, outcome });
      });
    }, 300);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  }, [request]);

  const current = sim?.request === request ? sim.outcome : null;
  const validated = current?.validated;
  const shown = current ? validated?.plan : plan;
  const short = wallet && validated ? shortfalls(validated.plan.picks, wallet) : [];
  const r = validated?.result;
  return (
    <div className="plan">
      <span className="plan-title">
        {validated && current?.issues.length ? "Compra alternativa validada" : "Plano de compra"} com até {fmtDiv(budgetDiv, divineEx)}
        {shown && <b>{r ? signed(r.gain) : `≈ ${signed(shown.gain)}`}% por {fmtDiv(shown.costDiv, divineEx)}</b>}
      </span>
      <span className="plan-items">
        {shown?.picks.map((u) => (
          <span key={`${u.slot}-${u.listingId}`} className="plan-item" onClick={validated ? () => openUrl(u.tradeUrl) : undefined} title={validated ? "Abrir a busca no trade" : undefined}>
            <em>{SLOT_LABELS[u.slot] ?? u.slot}</em> {parseItemText(u.itemText, u.name).title || u.name}{" "}
            <b>+{fmtNum(u.gain, 1)}%</b> <i>{u.priceDiv != null ? fmtDiv(u.priceDiv, divineEx) : "?"}</i>
          </span>
        ))}
      </span>
      {short.length > 0 && (
        <span className="small warn">
          Troque antes na Casa de Câmbio:{" "}
          {short.map((x) => `faltam ${fmtNum(x.need - x.have)} ${CURRENCY_LABELS[x.currency] ?? x.currency}`).join(", ")}
          {" "}(os vendedores pedem nessa moeda).
        </span>
      )}
      <div className="muted small" role="status">
        {!!current?.issues.length && <div className="warn">A simulação detectou problemas com {current.issues.join(", ")}.</div>}
        {r && (
          <div>
            Simulado em conjunto no PoB · DPS {signed(r.dpsPct)}% · vida efetiva {signed(r.ehpPct)}%
            {` · vida ${signed(r.life, 0)} · escudo de energia ${signed(r.energyShield, 0)} · res. caos ${signed(r.chaosRes, 0)} p.p.`}
            {r.warnings.length > 0 && <span className="warn"> · {r.warnings.join(" · ")}</span>}
          </div>
        )}
        {!current && (
          <div>
            Estimativa das trocas isoladas · DPS {signed(plan.dpsPct)}% · vida efetiva {signed(plan.ehpPct)}%
            {paused ? " · Aguardando o motor ficar livre." : " · Validando no PoB…"}
          </div>
        )}
        {current?.error && (
          <div className="warn">
            Falha ao validar no PoB. {current.error}{" "}
            <button className="btn small" onClick={() => setRetry((n) => n + 1)}>Tentar de novo</button>
          </div>
        )}
        {current && !validated && !current.error && <div className="warn">Nenhum dos conjuntos testados foi validado.</div>}
      </div>
    </div>
  );
}

function signed(v: number, d = 1) {
  return `${v >= 0 ? "+" : "−"}${fmtNum(Math.abs(v), d)}`;
}

function UpgradeRow({
  u, rank, share, badge, why,
}: { u: Ranked; rank: number; share: number; badge: string | null; divineEx: number; why?: string }) {
  const parsed = parseItemText(u.itemText, u.name);
  const color = RARITY_COLOR[parsed.rarity];
  const art = useArt({ name: parsed.title, base: parsed.base || u.name, rarity: parsed.rarity });
  const kind = SLOT_KIND[u.slot] ?? weaponKind("", parsed.base || u.name);
  const cur = CURRENCY_LABELS[u.priceCurrency] ?? u.priceCurrency;
  const curArt = currencyArt(u.priceCurrency);
  const amount = Number.isInteger(u.priceAmount) ? u.priceAmount : u.priceAmount.toFixed(1).replace(".", ",");
  const tip = useTooltip(() => <ItemCard raw={u.itemText} name={u.name} footer={<span className="tip-hint">Clique para abrir a busca no trade</span>} />);
  const top = rank === 0;
  const tier = TIER_LABEL[u.tier];
  return (
    <li
      className={`up r-${parsed.rarity} ${top ? "top" : ""}`}
      style={{ "--rc": color } as React.CSSProperties}
      onClick={() => openUrl(u.tradeUrl)}
      tabIndex={0}
      onKeyDown={(e) => e.key === "Enter" && openUrl(u.tradeUrl)}
      {...tip}
    >
      <span className="rank">{rank >= 0 ? ROMAN[rank] ?? rank + 1 : "·"}</span>
      <span className="up-art">
        {art ? <img src={art} alt="" draggable={false} /> : <Silhouette kind={kind} empty />}
      </span>
      <span className="up-id">
        <span className="up-slot">
          {SLOT_LABELS[u.slot] ?? u.slot}
          {tier && <em className="tier">{tier}</em>}
          {badge && <em className="crown">{badge}</em>}
        </span>
        <span className="up-name">{parsed.title || u.name}</span>
        {parsed.base && <span className="up-base">{parsed.base}</span>}
      </span>
      <span className="up-gains">
        <span className="gain total good" title="DPS × peso do dano + vida efetiva × peso da defesa">
          <b>{u.gain >= 0 ? "+" : "−"}{fmtNum(Math.abs(u.gain), 1)}%</b> no total
        </span>
        {u.helpsTargets && u.helpsTargets.length > 0 && (
          <span className="gain good" title="Metas de defesa que a build ainda não alcança">
            aproxima da meta de {u.helpsTargets.join(" e ")}
          </span>
        )}
        {gains(u).map((g) => (
          <span key={g.key} className={`gain ${g.cls} ${g.good ? "good" : "bad"}`}>
            <b>{g.value}</b> {g.label}
          </span>
        ))}
        {u.warnings.length > 0 && (
          <span className="up-warn"><Glyph.Warning />{u.warnings.join(" · ")}</span>
        )}
        {u.unsupported.length > 0 && (
          <span className="up-warn soft" title={u.unsupported.join("\n")}>
            <Glyph.Warning />
            {u.unsupported.length === 1 ? "1 mod que o PoB não calcula" : `${u.unsupported.length} mods que o PoB não calcula`}: o ganho real pode ser maior
          </span>
        )}
        {why && <span className="up-why">{why}</span>}
      </span>
      <span className="up-price">
        <span className="pv">
          <b>{amount}</b>
          {curArt ? <img className="cur" src={curArt} alt="" /> : null}
          <span className="pc">{cur}</span>
        </span>
        {u.priceDiv != null && u.priceCurrency !== "divine" && u.priceDiv >= 0.05 && (
          <span className="pdiv">≈ {fmtNum(u.priceDiv)} div</span>
        )}
        {u.perDiv != null && !u.unusable && <span className="perdiv">+{fmtNum(u.perDiv, 1)}% por div</span>}
        {rank >= 0 && !u.unusable && (
          <span className="value" title="Custo-benefício em relação ao melhor da lista">
            <i style={{ width: `${Math.max(0.03, Math.min(1, share)) * 100}%` }} />
          </span>
        )}
        <span className="open"><Glyph.External /> abrir no trade</span>
      </span>
    </li>
  );
}
