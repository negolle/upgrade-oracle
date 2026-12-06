import { openUrl } from "@tauri-apps/plugin-opener";
import { invoke } from "@tauri-apps/api/core";
import { shortfalls, type Wallet } from "../lib/wallet";
import type { Trend } from "../lib/history";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { BuildSummary, Upgrade } from "../lib/types";
import type { Plan, Ranked, SortMode, Targets } from "../lib/rank";
import { overheadDiv, upgradeListState, valueLeaders, weightedGains } from "../lib/rank";
import { formatPurchasePlan, validatePurchase, type PurchaseSim, type PurchaseValidation } from "../lib/purchasePlan";
import { CURRENCY_LABELS, SLOT_LABELS, fmtDiv, fmtNum, formatPrice, formatPriceAmount } from "../lib/format";
import { betterValue, listingKey } from "../lib/compare";
import { ECONOMY_GAIN, announcementRank, blockedUpgradeLevel, economicalUpgrades, lowestPriceWithoutLoss, priceSampleKey, unusuallyLowPrices } from "../lib/upgradeChoices";
import { changedSwapStats } from "../lib/swapStats";
import { milestoneDefence, milestoneKey, milestoneSwaps, milestoneUpgrade, type MilestoneSimulation } from "../lib/milestone";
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

type ComparedListing = { key: string; listing: Ranked; result?: Ranked };

type Gain = { key: string; value: string; label: string; good: boolean; cls: string };

function gains(u: Upgrade): Gain[] {
  const out: Gain[] = [];
  const add = (key: string, v: number, min: number, d: number, suf: string, label: string, cls = key) => {
    if (Math.abs(v) >= min) out.push({ key, value: signed(v, d) + suf, label, good: v > 0, cls });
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

const listingTitle = (u: Upgrade) => parseItemText(u.itemText, u.name).title || u.name;

export function UpgradeList({
  upgrades, filter, setFilter, slots, liveRates, sort, setSort, plan, budgetDiv, planBudget, wallet, minGain, divineEx, league, weights, goals, simulationPaused, trends,
  candidates, completedSlots, build, comparison, scenario, buildLevel, onCompare, onClearComparison,
}: {
  trends: Trend[];
  planBudget: number;
  wallet: Wallet | null;
  liveRates?: boolean;
  weights: { dps: number; ehp: number };
  goals?: Targets;
  simulationPaused: boolean;
  upgrades: Ranked[];
  candidates: Upgrade[];
  completedSlots: ReadonlySet<string>;
  build: BuildSummary | null;
  filter: string;
  setFilter: (s: string) => void;
  slots: string[];
  sort: SortMode;
  setSort: (s: SortMode) => void;
  plan: Plan | null;
  budgetDiv: number;
  minGain: number;
  divineEx: number;
  league: string;
  comparison: ComparedListing[];
  scenario: string;
  buildLevel?: number;
  onCompare: (u: Ranked) => void;
  onClearComparison: () => void;
}) {
  const [showHidden, setShowHidden] = useState(false);
  const [showMilestone, setShowMilestone] = useState(false);
  const [retry, setRetry] = useState(0);
  const lowPrices = useMemo(() => unusuallyLowPrices(candidates, completedSlots, buildLevel), [candidates, completedSlots, buildLevel]);
  const economical = useMemo(() => economicalUpgrades(upgrades, completedSlots, buildLevel), [upgrades, completedSlots, buildLevel]);
  const penalty = build?.assumptions?.nextResistancePenalty;
  const request = useMemo(() => penalty == null || simulationPaused ? null : { build, swaps: milestoneSwaps(candidates), retry }, [build, candidates, penalty, retry, simulationPaused]);
  const pending = useRef<{ request: typeof request; promise: Promise<Preview> } | null>(null);
  const [preview, setPreview] = useState<{ request: typeof request; outcome: Preview } | null>(null);
  useEffect(() => {
    if (!showMilestone || !request || simulationPaused) return;
    let live = true;
    if (pending.current?.request !== request) {
      const { swaps } = request;
      const promise = invoke<MilestoneSimulation>("simulate_next_milestone", { swaps: [...swaps.values()] }).then(
        ({ base, results }): Preview => ({ base, rows: new Map([...swaps.keys()].map((key, i) => [key, results[i]])) }),
        (): Preview => ({ error: true }),
      );
      pending.current = { request, promise };
    }
    void pending.current.promise.then((outcome) => {
      if (live) setPreview({ request, outcome });
    });
    return () => { live = false; };
  }, [showMilestone, request, simulationPaused]);

  const outcome = showMilestone && !simulationPaused && preview?.request === request ? preview.outcome : null;
  const milestone = outcome && "base" in outcome ? outcome : null;
  const campaignRow = (u: Ranked) => {
    if (!milestone) return undefined;
    const stats = milestone.rows.get(milestoneKey(u));
    return stats ? milestoneUpgrade(stats, milestone.base, goals ?? NO_GOALS) : null;
  };
  const milestoneControl = penalty != null && (
    <details className="upgrade-detail" onToggle={(e) => setShowMilestone(e.currentTarget.open)}>
      <summary>Prévia do próximo marco</summary>
      <div className="detail-body">
        <div className="small muted">{signed(penalty, 0)}% de penalidade elemental</div>
        <div className="small muted" role="status">
          {milestone ? <MilestoneBase stats={milestone.base} /> : outcome ? (
            <span className="warn">
              Falha ao simular no PoB. <button type="button" className="link" onClick={() => setRetry((n) => n + 1)}>Tentar de novo</button>
            </span>
          ) : simulationPaused ? "Aguardando o PoB ficar livre…" : "Simulando no PoB…"}
        </div>
      </div>
    </details>
  );
  const comparisonPanel = comparison.length > 0 && (
    <ComparisonPanel pins={comparison} scenario={scenario} buildLevel={buildLevel} clear={onClearComparison} />
  );
  const visible = upgrades.filter((u) => !u.hidden);
  const listState = upgradeListState(candidates.length, visible.length);
  const hidden = upgrades.filter((u) => u.hidden);
  const compareAction = (u: Ranked) => ({
    pinned: comparison.some((pin) => pin.key === listingKey(u)),
    onCompare: () => onCompare(u),
    equipped: build?.items.find((item) => item.slot === u.slot),
  });
  const blockedLevel = (u: Ranked) => blockedUpgradeLevel(u, buildLevel);
  const usable = visible.filter((u) => !u.unusable && blockedLevel(u) == null);
  const [topValue, nextValue] = valueLeaders(usable);
  const safeAlternative = topValue && lowestPriceWithoutLoss(topValue, upgrades, completedSlots, buildLevel);
  const bestValue = topValue?.value ?? 0;
  const topGain = usable.reduce<Ranked | null>((a, u) => (!a || u.gain > a.gain ? u : a), null);
  const others = visible.filter((u) => u !== topValue);
  const rankedOthers = topValue && sort === "value"
    ? usable.filter((u) => u !== topValue && Number.isFinite(u.value) && u.value > 0)
    : others;
  const otherRanks = new Map(rankedOthers.map((u, i) => [u, announcementRank(i, sort, !!topValue)]));
  const filterSlots = filter === "all" || slots.includes(filter) ? slots : [...slots, filter];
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
        <h3>{topValue ? "Melhor custo-benefício" : "Upgrades"}</h3>
        {filter !== "all" && <span className="muted">{SLOT_LABELS[filter] ?? filter}</span>}
      </header>
      {topValue && (
        <ul className="results">
          <UpgradeRow key={`${topValue.slot}-${listingKey(topValue)}`} u={topValue} featured rank={-1} share={0} badge={topValue === topGain ? "Maior ganho" : null}
            divineEx={divineEx} lowPrice={lowPrices.get(priceSampleKey(topValue))} milestone={campaignRow(topValue)}
            {...compareAction(topValue)} />
        </ul>
      )}
      {listState !== "idle" && (
        <nav className="subtabs" role="tablist" aria-label="Filtrar por espaço">
          <button role="tab" aria-selected={filter === "all"} className={filter === "all" ? "on" : ""} onClick={() => setFilter("all")}>
            Todos
          </button>
          {filterSlots.map((s) => (
            <button key={s} role="tab" aria-selected={filter === s} className={filter === s ? "on" : ""} onClick={() => setFilter(s)}>
              {SLOT_LABELS[s] ?? s}
            </button>
          ))}
        </nav>
      )}
      {listState === "filtered" && (
        <p className="muted small empty-list">
          {upgrades.length ? "Nenhum upgrade passa pelos filtros atuais." : "Nenhum upgrade neste espaço."}
        </p>
      )}
      <div className="upgrade-details">
        {topValue && (
          <ValueExplanation key={JSON.stringify([filter, topValue.slot, listingKey(topValue)])}
            leader={topValue} next={nextValue} weights={weights} fixedDiv={overheadDiv(budgetDiv)} />
        )}
        {topValue && safeAlternative && (
          <details className="upgrade-detail" key={JSON.stringify([topValue.slot, listingKey(topValue), listingKey(safeAlternative)])}>
            <summary>Alternativa que preserva DPS e vida efetiva</summary>
            <div className="detail-body small muted">
              O líder sacrifica {topValue.dpsPct < 0 ? "DPS" : "vida efetiva"}. A mais barata entre as opções do mesmo espaço que preservam os dois é{" "}
              <button type="button" className="link" onClick={() => void openUrl(safeAlternative.tradeUrl)} title="Abrir a busca no trade">{listingTitle(safeAlternative)}</button>
              {" · "}{formatPrice(safeAlternative)} · DPS {signed(safeAlternative.dpsPct)}% · Vida efetiva {signed(safeAlternative.ehpPct)}%.
            </div>
          </details>
        )}
        {plan && plan.picks.length > 0 && (
          <PlanCard plan={plan} budgetDiv={planBudget} divineEx={divineEx} league={league} weights={weights} wallet={wallet} goals={goals ?? NO_GOALS} paused={simulationPaused} lowPrices={lowPrices} />
        )}
        {comparisonPanel}
        {milestoneControl}
        <PriceTrends trends={trends.filter((t) => filter === "all" || t.slot === filter)} divineEx={divineEx} />
        {economical.length > 0 && (
          <details className="upgrade-detail">
            <summary>Opções econômicas ({economical.length})</summary>
            <div className="detail-body small">
              <div className="muted">Menor preço com pelo menos {fmtNum(ECONOMY_GAIN * 100)}% do maior ganho no espaço.</div>
              {economical.map(({ best, cheaper, savingEx }) => (
                <div key={cheaper.slot}>
                  <b>{SLOT_LABELS[cheaper.slot] ?? cheaper.slot}</b>{" · "}
                  <button type="button" className="link" onClick={() => openUrl(cheaper.tradeUrl)} title="Abrir a busca no trade">
                    {listingTitle(cheaper)}
                  </button>{" · "}
                  +{fmtNum(cheaper.gain, 1)}% por {formatPrice(cheaper)}{" · "}
                  Economiza ≈ {fmtDiv(savingEx / divineEx, divineEx)} frente a {listingTitle(best)} (+{fmtNum(best.gain, 1)}% por {formatPrice(best)}).
                  <LowPriceWarning sample={lowPrices.get(priceSampleKey(cheaper))} divineEx={divineEx} />
                </div>
              ))}
            </div>
          </details>
        )}
      </div>
      {others.length > 0 && (
        <div className="upgrade-list-head">
          <h4>{topValue ? "Outros anúncios" : "Anúncios"}</h4>
          <nav className="sort-modes" role="tablist" aria-label="Ordenar anúncios">
            {SORTS.map((m) => (
              <button key={m.id} role="tab" title={m.title} aria-selected={sort === m.id} className={sort === m.id ? "on" : ""} onClick={() => setSort(m.id)}>
                {m.label}
              </button>
            ))}
          </nav>
        </div>
      )}
      <ol className="results">
        {others.map((u, i) => (
          <UpgradeRow
            key={`${u.slot}-${u.listingId}-${i}`}
            u={u}
            rank={otherRanks.get(u) ?? -1}
            share={bestValue > 0 ? u.value / bestValue : 0}
            badge={u === topGain ? "Maior ganho" : null}
            divineEx={divineEx}
            lowPrice={lowPrices.get(priceSampleKey(u))}
            requiredLevel={blockedLevel(u)}
            milestone={campaignRow(u)}
            {...compareAction(u)}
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
                <UpgradeRow key={`h-${u.slot}-${u.listingId}-${i}`} u={u} rank={-1} share={0} badge={null} divineEx={divineEx}
                  lowPrice={lowPrices.get(priceSampleKey(u))} requiredLevel={blockedLevel(u)}
                  why={whyHidden(u, minGain, divineEx)} milestone={campaignRow(u)} {...compareAction(u)} />
              ))}
            </ol>
          )}
        </div>
      )}
      {listState !== "idle" && (
        <p className="muted small hint">Ganhos simulados no PoB · {liveRates ? "Cotação poe.ninja" : "Cotação aproximada"} · 1 div = {fmtNum(divineEx)} ex</p>
      )}
    </section>
  );
}

type LowPriceSample = { medianEx: number; peers: number };

export function UpgradeNotice({ children, title }: { children: ReactNode; title?: string }) {
  return <span className="upgrade-notice" title={title}><Glyph.Warning /><span>{children}</span></span>;
}

function LowPriceWarning({ sample, divineEx }: { sample?: LowPriceSample; divineEx: number }) {
  if (!sample) return null;
  return (
    <UpgradeNotice title={`Mediana de ${sample.peers} anúncios comparáveis desta busca. Confira o preço no trade.`}>
      Preço atípico · mediana ≈ {fmtDiv(sample.medianEx / divineEx, divineEx)}
    </UpgradeNotice>
  );
}

function ValueExplanation({ leader, next, weights, fixedDiv }: {
  leader: Ranked; next?: Ranked; weights: { dps: number; ehp: number }; fixedDiv: number;
}) {
  const { dps, ehp } = weightedGains(leader, weights);
  const points = (v: number) => `${signed(v, 2)} p.p.`;
  const score = (u: Ranked) => fmtNum(u.value, 4);
  const tie = next && leader.value === next.value;
  return (
    <details className="upgrade-detail">
      <summary>Por que lidera?</summary>
      <div className="detail-body small muted">
        DPS {points(dps)} · Vida efetiva {points(ehp)} com seus pesos = {points(leader.gain)} de ganho.
        <br />
        Nota ≈ <b>{score(leader)}</b> · ganho ÷ ({fmtNum(leader.priceDiv ?? 0, 4)} div de preço + {fmtNum(fixedDiv, 4)} div fixos).
        <br />
        {gains(leader).map((g) => `${g.value} ${g.label}`).join(" · ")}
        {next && (
          <><br />Em segundo, {listingTitle(next)} ({SLOT_LABELS[next.slot] ?? next.slot}) ganha {points(next.gain)} por {formatPrice(next)} · nota ≈ {score(next)}.
            {tie && (leader.gain > next.gain ? " O maior ganho desempata." : " Empate em nota e ganho.")}</>
        )}
      </div>
    </details>
  );
}

type Preview = { base: MilestoneSimulation["base"]; rows: Map<string, MilestoneSimulation["results"][number]> } | { error: true };
type MilestoneRow = ReturnType<typeof milestoneUpgrade>;

function MilestoneBase({ stats }: { stats: MilestoneSimulation["base"] }) {
  const { resistances, ehp } = milestoneDefence(stats);
  const missing = resistances.filter((r) => r.missing > 0).map((r) => `${fmtNum(r.missing)} p.p. de ${r.label}`);
  return (
    <span>
      Sua build no marco · {missing.length ? `faltam ${missing.join(", ")}` : "resistências no teto"}
      {ehp != null && ` · vida efetiva ${fmtNum(ehp, 0)}`}
    </span>
  );
}

function MilestoneDetails({ result }: { result: MilestoneRow | null }) {
  if (!result) return <span className="milestone-upgrade muted small">No marco · item sem simulação</span>;
  const below = result.resistances.filter((r) => r.missing > 0).map((r) => `${r.label} ${fmtNum(r.value)}%`);
  const risks = [
    result.negative.length > 0 && `resistência negativa (${result.negative.join(", ")})`,
    result.breaks.length > 0 && `abaixo da meta de ${result.breaks.join(" e ")}`,
  ].filter(Boolean);
  return (
    <span className="milestone-upgrade muted small">
      No marco · vida efetiva {result.ehp == null ? "—" : fmtNum(result.ehp, 0)}
      {result.ehpPct != null && <span title="Em relação à sua build no marco"> ({signed(result.ehpPct)}%)</span>}
      {below.length ? ` · abaixo do teto (${below.join(", ")})` : " · resistências no teto"}
      {risks.length > 0 && <UpgradeNotice>{risks.join(" · ")}</UpgradeNotice>}
    </span>
  );
}

const COMPARE_GAINS = [
  ["DPS", "dpsPct", "%"],
  ["Vida efetiva (EHP)", "ehpPct", "%"],
  ["Vida", "life", ""],
  ["Escudo de energia (ES)", "energyShield", ""],
  ["Res. fogo", "fireRes", " p.p."],
  ["Res. frio", "coldRes", " p.p."],
  ["Res. raio", "lightningRes", " p.p."],
  ["Res. caos", "chaosRes", " p.p."],
  ["Vel. de movimento", "movementSpeed", " p.p."],
  ["Ganho por div", "perDiv", "%"],
] as const;

function ComparisonPanel({ pins, scenario, buildLevel, clear }: {
  pins: ComparedListing[];
  scenario: string;
  buildLevel?: number;
  clear: () => void;
}) {
  const titles = pins.map(({ listing }) => parseItemText(listing.itemText, listing.name));
  const levels = pins.map(({ listing }, i) => listing.requirements?.level ?? titles[i].levelReq);
  const breaks = pins.map(({ result }, i) => {
    const level = levels[i];
    if (level != null && buildLevel != null && level > buildLevel) return 1;
    return result && Number(result.unusable);
  });
  const row = (label: string, values: (number | null | undefined)[], prefer: "higher" | "lower", format: (v: number) => string) => {
    const best = betterValue(values[0], values[1], prefer);
    return (
      <tr key={label}>
        <th scope="row">{label}</th>
        {values.map((v, i) => (
          <td key={pins[i].key} className={best === i ? "compare-best" : undefined}>
            {v == null || !Number.isFinite(v) ? "—" : format(v)}
          </td>
        ))}
      </tr>
    );
  };
  return (
    <details className="upgrade-detail">
      <summary>Comparação ({pins.length}/2)</summary>
      <div className="up-compare detail-body">
        <div className="compare-head">
          <span className="muted small">Foco atual · {scenario}</span>
          <button type="button" className="link" onClick={clear}>Limpar comparação</button>
        </div>
        {pins.length === 1 ? (
          <p className="small">{titles[0].title || pins[0].listing.name} fixado. Escolha outro anúncio.</p>
        ) : (
          <>
            {pins.some(({ result }) => !result) && <p className="muted small">Há anúncios sem simulação neste foco.</p>}
            <table aria-label="Comparação de anúncios">
              <thead>
                <tr><td />{pins.map(({ key, listing }, i) => <th key={key} scope="col">{titles[i].title || listing.name}</th>)}</tr>
              </thead>
              <tbody>
                <tr>
                  <th scope="row">Espaço</th>
                  {pins.map(({ key, listing }) => <td key={key}>{SLOT_LABELS[listing.slot] ?? listing.slot}</td>)}
                </tr>
                {row("Preço em ex", pins.map(({ listing }) => listing.priceEx), "lower", (v) => `${fmtNum(v)} ex`)}
                {row("Preço em div", pins.map(({ listing }) => listing.priceDiv), "lower", (v) => `${fmtNum(v, 3)} div`)}
                {COMPARE_GAINS.map(([label, key, unit]) => {
                  const values = pins.map(({ result }) => result?.[key]);
                  if (key === "movementSpeed" && !values.some((v) => v != null && Math.abs(v) >= 0.05)) return null;
                  return row(label, values, "higher", (v) => `${signed(v)}${unit}`);
                })}
                {row("Nível exigido", levels, "lower", fmtNum)}
                {row("Força exigida", pins.map(({ listing }) => listing.requirements?.str), "lower", fmtNum)}
                {row("Destreza exigida", pins.map(({ listing }) => listing.requirements?.dex), "lower", fmtNum)}
                {row("Inteligência exigida", pins.map(({ listing }) => listing.requirements?.int), "lower", fmtNum)}
                {row("Quebra requisito?", breaks, "lower", (v) => v ? "Sim" : "Não")}
                <tr>
                  <th scope="row">Trade</th>
                  {pins.map(({ key, listing }) => (
                    <td key={key}><ComparisonTrade listing={listing} /></td>
                  ))}
                </tr>
              </tbody>
            </table>
          </>
        )}
      </div>
    </details>
  );
}

function ComparisonTrade({ listing: { tradeUrl, whisper } }: { listing: Ranked }) {
  const [copyLabel, setCopyLabel] = useState("Copiar compra");
  return (
    <div className="compare-trade">
      <a href={tradeUrl} onClick={(e) => { e.preventDefault(); void openUrl(tradeUrl); }}>
        Abrir no trade <Glyph.External />
      </a>
      {whisper && (
        <button type="button" className="link" onClick={() => {
          void invoke("copy_text", { text: whisper }).then(() => setCopyLabel("Copiado"), () => setCopyLabel("Falha ao copiar"));
        }}>{copyLabel}</button>
      )}
    </div>
  );
}

/** How the cheapest upgrade of each slot moved since an earlier search. */
function PriceTrends({ trends, divineEx }: { trends: Trend[]; divineEx: number }) {
  const shown = trends.filter((t) => t.cheapestChangePct != null && Math.abs(t.cheapestChangePct) >= 5);
  if (!shown.length) return null;
  const days = (ms: number) => {
    const d = ms / (24 * 3600 * 1000);
    return d >= 1 ? `${fmtNum(d, 0)} dia${Math.round(d) > 1 ? "s" : ""}` : `${fmtNum(Math.max(1, d * 24), 0)} h`;
  };
  return (
    <details className="upgrade-detail">
      <summary>Histórico de preços</summary>
      <ul className="price-trends detail-body muted small">
        {shown.map((t) => {
          const c = t.cheapestChangePct ?? 0;
          return (
            <li key={t.slot} className={c < 0 ? "falling" : "rising"}>
              <b>{SLOT_LABELS[t.slot] ?? t.slot}</b> · menor preço {signed(c, 0)}% em{" "}
              {days(t.now.at - t.then.at)} ({fmtDiv(t.then.cheapestDiv ?? 0, divineEx)} → {fmtDiv(t.now.cheapestDiv ?? 0, divineEx)})
            </li>
          );
        })}
      </ul>
    </details>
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
      return `Meta afetada · ${(u.breaksTargets ?? []).join(" e ")}`;
    default:
      return "";
  }
}

function PlanCard({ plan, budgetDiv, divineEx, league, weights: { dps, ehp }, wallet, goals, paused, lowPrices }: {
  plan: Plan;
  budgetDiv: number;
  divineEx: number;
  league: string;
  weights: { dps: number; ehp: number };
  wallet: Wallet | null;
  goals: Targets;
  paused: boolean;
  lowPrices: ReadonlyMap<string, LowPriceSample>;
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
  const copy = validated && formatPurchasePlan(validated, league, divineEx);
  const status = validated
    ? current?.issues.length ? "Alternativa validada" : "Validado no PoB"
    : current?.error ? "Falha na validação"
      : current ? "Sem plano validado" : paused ? "Aguardando PoB" : "Validando no PoB…";
  return (
    <details className="upgrade-detail purchase-plan">
      <summary>Plano de compra <span className="muted" role="status">· {status}
        {r && shown && <> · <b>{signed(r.gain)}% por {fmtDiv(shown.costDiv, divineEx)}</b></>}
      </span></summary>
      <div className="plan detail-body">
        <div className="small muted">Limite do plano · {fmtDiv(budgetDiv, divineEx)}</div>
        <span className="plan-items">
          {shown?.picks.map((u) => {
            const label = <><em>{SLOT_LABELS[u.slot] ?? u.slot}</em> {listingTitle(u)} · <b>{signed(u.gain)}%</b> · {formatPrice(u)}</>;
            return (
              <span key={`${u.slot}-${u.listingId}`} className="plan-item">
                {validated ? <button type="button" className="link" onClick={() => void openUrl(u.tradeUrl)} title="Abrir no trade">{label} <Glyph.External /></button> : label}
                <LowPriceWarning sample={lowPrices.get(priceSampleKey(u))} divineEx={divineEx} />
              </span>
            );
          })}
        </span>
        {copy && <CopyPlan key={copy} text={copy} />}
        {short.length > 0 && (
          <UpgradeNotice>Troque na Casa de Câmbio · faltam {short.map((x) => `${fmtNum(x.need - x.have)} ${CURRENCY_LABELS[x.currency] ?? x.currency}`).join(", ")}</UpgradeNotice>
        )}
        <div className="muted small" role="status">
          {!!current?.issues.length && <UpgradeNotice>Plano original · {current.issues.join(" · ")}</UpgradeNotice>}
          {r && (
            <div>
              Simulado em conjunto no PoB · DPS {signed(r.dpsPct)}% · vida efetiva {signed(r.ehpPct)}%
              {` · vida ${signed(r.life, 0)} · escudo de energia ${signed(r.energyShield, 0)} · res. caos ${signed(r.chaosRes, 0)} p.p.`}
              {r.warnings.length > 0 && <div><UpgradeNotice>{r.warnings.join(" · ")}</UpgradeNotice></div>}
            </div>
          )}
          {!current && (
            <div>
              Estimativa · {signed(plan.gain)}% por {fmtDiv(plan.costDiv, divineEx)} · DPS {signed(plan.dpsPct)}% · vida efetiva {signed(plan.ehpPct)}%
            </div>
          )}
          {current?.error && (
            <div className="warn">
              Falha ao validar no PoB. {current.error}{" "}
              <button className="btn small" onClick={() => setRetry((n) => n + 1)}>Tentar de novo</button>
            </div>
          )}
        </div>
      </div>
    </details>
  );
}

function CopyPlan({ text }: { text: string }) {
  const [status, setStatus] = useState("");
  const [copying, setCopying] = useState(false);
  async function copy() {
    setCopying(true);
    setStatus("");
    try {
      await invoke("copy_text", { text });
      setStatus("Plano copiado.");
    } catch {
      setStatus("Falha ao copiar.");
    } finally {
      setCopying(false);
    }
  }
  return (
    <div>
      <button type="button" className="btn small" disabled={copying} onClick={copy}>Copiar plano</button>
      <span className="muted small" role="status"> {status}</span>
    </div>
  );
}

function signed(v: number, d = 1) {
  return `${v >= 0 ? "+" : "−"}${fmtNum(Math.abs(v), d)}`;
}

function UpgradeRow({
  u, featured = false, rank, share, badge, why, milestone, pinned, onCompare, divineEx, lowPrice, requiredLevel, equipped,
}: { u: Ranked; featured?: boolean; rank: number; share: number; badge: string | null; divineEx: number; lowPrice?: LowPriceSample; why?: string; milestone?: MilestoneRow | null; pinned: boolean; onCompare: () => void; requiredLevel?: number; equipped?: BuildSummary["items"][number] }) {
  const parsed = parseItemText(u.itemText, u.name);
  const color = RARITY_COLOR[parsed.rarity];
  const art = useArt({ name: parsed.title, base: parsed.base || u.name, rarity: parsed.rarity });
  const kind = SLOT_KIND[u.slot] ?? weaponKind("", parsed.base || u.name);
  const cur = CURRENCY_LABELS[u.priceCurrency] ?? u.priceCurrency;
  const curArt = currencyArt(u.priceCurrency);
  const amount = formatPriceAmount(u.priceAmount);
  const tip = useTooltip(() => <ItemCard raw={u.itemText} name={u.name} footer={<span className="tip-hint">Clique para abrir a busca no trade</span>} />);
  const tier = TIER_LABEL[u.tier];
  const changes = changedSwapStats(u.swapStats);
  return (
    <li
      className={`up r-${parsed.rarity}${featured ? " top" : ""}`}
      style={{ "--rc": color } as React.CSSProperties}
      onClick={() => openUrl(u.tradeUrl)}
      {...tip}
    >
      {!featured && <span className="rank">{rank >= 0 ? ROMAN[rank] ?? rank + 1 : "·"}</span>}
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
          <b>{signed(u.gain)}%</b> de ganho
        </span>
        {u.helpsTargets && u.helpsTargets.length > 0 && (
          <span className="gain good" title="Metas de defesa que a build ainda não alcança">
            aproxima da meta de {u.helpsTargets.join(" e ")}
          </span>
        )}
        {gains(u).filter((g) => !featured || g.key === "dps" || g.key === "ehp").map((g) => (
          <span key={g.key} className={`gain ${g.cls} ${g.good ? "good" : "bad"}`}>
            <b>{g.value}</b> {g.label}
          </span>
        ))}
        {milestone !== undefined && <MilestoneDetails result={milestone} />}
        <LowPriceWarning sample={lowPrice} divineEx={divineEx} />
        {requiredLevel != null && <UpgradeNotice>Exige nível {fmtNum(requiredLevel, 0)}</UpgradeNotice>}
        {u.warnings.length > 0 && (
          <UpgradeNotice>{u.warnings.join(" · ")}</UpgradeNotice>
        )}
        {u.unsupported.length > 0 && (
          <span className="up-why" title={u.unsupported.join("\n")}>
            PoB ignora {u.unsupported.length} {u.unsupported.length === 1 ? "mod" : "mods"}
          </span>
        )}
        {why && (u.hidden === "target" ? <UpgradeNotice>{why}</UpgradeNotice> : <span className="up-why">{why}</span>)}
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
        {rank >= 0 && !u.unusable && share > 0 && (
          <span className="value" title="Custo-benefício em relação ao melhor da lista">
            <i style={{ width: `${Math.max(0.03, Math.min(1, share)) * 100}%` }} />
          </span>
        )}
        <a className={featured ? "btn primary small trade-action" : "trade-action"} href={u.tradeUrl}
          onClick={(e) => { e.preventDefault(); e.stopPropagation(); void openUrl(u.tradeUrl); }}>
          Abrir no trade <Glyph.External />
        </a>
        <button type="button" className="link compare-toggle" aria-pressed={pinned}
          onClick={(e) => { e.stopPropagation(); onCompare(); }}>
          Comparar
        </button>
      </span>
      {changes.length > 0 && (
        <details className="upgrade-detail up-swap" onClick={(e) => e.stopPropagation()}>
          <summary>Antes e depois</summary>
          <div className="up-compare detail-body">
            <div>Equipado · {equipped ? (equipped.name || equipped.base) : "Espaço vazio"}</div>
            <table aria-label="Atributos da build antes e depois da troca">
              <thead><tr><td /><th scope="col">Antes</th><th scope="col">Com o anúncio</th></tr></thead>
              <tbody>
                {changes.map(({ key, label, before, after, increased }) => (
                  <tr key={key}><th scope="row">{label}</th><td>{before}</td><td className={increased ? "good" : "bad"}>{after}</td></tr>
                ))}
              </tbody>
            </table>
          </div>
        </details>
      )}
    </li>
  );
}
