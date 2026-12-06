import { useEffect, useMemo, useState } from "react";
import {
  list, pct, currencyOfStep, SIDE_PT, SLOT_PT,
  type CraftReport, type OracleAffix, type OracleResult, type Strategy, type Target, type Tip,
} from "../lib/oracle";
import { CurrencyOrb, Glyph, Silhouette, weaponKind, type SilhouetteKind } from "../ui/icons";
import { RARITY_COLOR, rarityOf } from "../lib/item";
import { currencyArt, useArt } from "../lib/art";
import { craftBudget, craftWalletEx } from "../lib/craftBudget";
import type { Wallet } from "../lib/wallet";

/** Real currency art when known, the drawn orb otherwise. `tier` marks Greater/Perfect. */
export function Currency({ id, tier, title }: { id: string; tier?: "greater" | "perfect"; title?: string }) {
  const src = currencyArt(id);
  const [state, setState] = useState<"loading" | "ok" | "broken">("loading");
  useEffect(() => setState("loading"), [src]);
  // The drawn orb stays until the real art has actually loaded, so a slow or blocked
  // image never shows the browser's broken-image frame.
  return (
    <span className={`cur-ic ${tier ?? ""}`} title={title}>
      {src && state !== "broken" && (
        <img src={src} alt="" hidden={state !== "ok"} onLoad={() => setState("ok")} onError={() => setState("broken")} />
      )}
      {state !== "ok" && <CurrencyOrb currency={id} />}
      {tier && <i>{tier === "greater" ? "M" : "P"}</i>}
    </span>
  );
}
const stepTier = (label: string): "greater" | "perfect" | undefined =>
  /Perfeit/.test(label) ? "perfect" : /Maior/.test(label) && !/Exaltação Maior \+/.test(label) ? "greater" : undefined;

const fmt = (v: number | undefined, d = 1) => (v == null ? "–" : `${v > 0 ? "+" : ""}${v.toFixed(d)}`);

const KIND_BY_TYPE: Record<string, SilhouetteKind> = {
  Helmet: "helmet", "Body Armour": "body", Gloves: "gloves", Boots: "boots", Belt: "belt", Ring: "ring", Amulet: "amulet",
};

/** The whole analysis of one item. `compact` stacks everything for the floating window. */
export function OracleReport({ result, compact, hideCompare }: { result: OracleResult; compact?: boolean; hideCompare?: boolean }) {
  const { engine } = result;
  const report = result.report!;
  const affixes = list<OracleAffix>(engine.affixes);
  const maxValue = Math.max(0.01, ...affixes.map((a) => Math.abs(a.value ?? 0)), ...report.targets.map((t) => t.value));
  const verdictCls = `verdict v-${report.verdictKind}`;
  return (
    <div className={`oracle-report ${compact ? "compact" : ""}`}>
      <header className={verdictCls}>
        {!engine.item.unidentified && <GradeRing grade={report.grade} kind={report.verdictKind} />}
        <div className="verdict-text">
          {!engine.item.unidentified && (
            <span className="eyebrow">
              {engine.buildLoaded ? <>Para a sua build{engine.slot ? <> · {SLOT_PT[engine.slot] ?? engine.slot}</> : null}</> : "Sem build importada: avaliação por tier"}
            </span>
          )}
          <h2>{report.verdict}</h2>
          {!hideCompare && engine.buildLoaded && engine.current && (
            <div className="vs-equipped">
              {/* Same threshold as the item panel: an identical item is not "better". */}
              <span className={engine.current.gain > 0.5 ? "better" : engine.current.gain < -0.5 ? "worse-than" : ""}>
                {engine.current.gain > 0.5 ? "Melhor que" : engine.current.gain < -0.5 ? "Pior que" : "Parecido com"}{" "}
                {engine.equipped ? <b>{engine.equipped.name}</b> : "o equipado"}
              </span>
              <span><Glyph.Dps className="dps" /> {fmt(engine.current.dpsPct)}% DPS</span>
              <span><Glyph.Ehp className="def" /> {fmt(engine.current.ehpPct)}% vida efetiva</span>
              {list(engine.current.warnings).map((w) => (
                <span key={w} className="worse-than">{w}</span>
              ))}
            </div>
          )}
        </div>
      </header>

      <div className="oracle-grid">
        <div className="oracle-col">
          <AnnotatedItem result={result} maxValue={maxValue} />
          {result.missing.length > 0 && (
            <div className="note warn">
              <Glyph.Warning /> {result.missing.length} linha{result.missing.length > 1 ? "s" : ""} sem tradução ficou de fora:
              <ul>{result.missing.map((m) => <li key={m}>{m}</li>)}</ul>
            </div>
          )}
        </div>
        <div className="oracle-col">
          <TipList tips={report.tips} />
          {report.targets.length > 0 && <Targets targets={report.targets} maxValue={maxValue} />}
        </div>
      </div>

      {report.strategies.length > 0 && (
        <Strategies
          strategies={report.strategies}
          rates={report}
          buildLoaded={engine.buildLoaded}
          alreadyExcellent={report.currentScore >= report.excellentScore}
        />
      )}

      {report.strategies.length > 0 && (
        <p className="fine-print muted">
          {report.trials.toLocaleString("pt-BR")} simulações por caminho, com os mods que podem cair no nível do item {engine.item.itemLevel}.{" "}
          {report.weightsEstimated && "A GGG não publica a chance de cada mod no PoE2: os pesos são estimados (tiers altos são mais raros). "}
          Custos em exalts pela cotação do poe.ninja da liga (ou a tabela aproximada, sem conexão).
        </p>
      )}
    </div>
  );
}

function GradeRing({ grade, kind }: { grade: number; kind: string }) {
  const r = 30;
  const c = 2 * Math.PI * r;
  return (
    <div className={`grade-ring g-${kind}`} title="Quanto o item já chega perto do melhor que essa base pode ser para a sua build">
      <svg viewBox="0 0 72 72">
        <circle cx="36" cy="36" r={r} className="track" />
        <circle cx="36" cy="36" r={r} className="fill" strokeDasharray={`${(c * grade) / 100} ${c}`} transform="rotate(-90 36 36)" />
      </svg>
      <span className="num">{grade.toFixed(0)}</span>
      <span className="lbl">nota</span>
    </div>
  );
}

function tierClass(a: { tier?: number; tierCount?: number }) {
  if (!a.tier || !a.tierCount) return "t-unknown";
  const q = a.tierCount > 1 ? (a.tierCount - a.tier) / (a.tierCount - 1) : 1;
  return q >= 0.85 ? "t-top" : q >= 0.6 ? "t-high" : q >= 0.3 ? "t-mid" : "t-low";
}

function AnnotatedItem({ result, maxValue }: { result: OracleResult; maxValue: number }) {
  const { engine } = result;
  const report = result.report!;
  const it = engine.item;
  const rarity = rarityOf(it.rarity);
  const color = RARITY_COLOR[rarity];
  const affixes = list<OracleAffix>(engine.affixes);
  const [title, base] = it.name.includes(", ") ? it.name.split(", ") : [it.name, ""];
  const kind = KIND_BY_TYPE[it.type] ?? weaponKind(it.type, it.base);
  const art = useArt({ name: it.name, base: it.base, rarity });
  const [artState, setArtState] = useState<"loading" | "ok" | "broken">("loading");
  useEffect(() => setArtState("loading"), [art]);
  const rows = (side: "Prefix" | "Suffix", open: number) => (
    <>
      {affixes.filter((a) => a.type === side).map((a, i) => <AffixRow key={`${side}${i}`} a={a} maxValue={maxValue} />)}
      {Array.from({ length: open }, (_, i) => (
        <div key={`open${side}${i}`} className="affix vacant">
          <span className={`side ${side === "Prefix" ? "p" : "s"}`}>{side === "Prefix" ? "P" : "S"}</span>
          <span className="open-text">Vaga de {SIDE_PT[side].toLowerCase()} livre</span>
        </div>
      ))}
    </>
  );
  const unknown = affixes.filter((a) => !a.type);
  return (
    <section className={`item-card annotated r-${rarity}`} style={{ "--rc": color } as React.CSSProperties}>
      <header className={base ? "two" : ""}>
        <span className="t">{title}</span>
        {base && <span className="t">{base}</span>}
      </header>
      <div className="body">
        <div className="item-meta">
          <span className={`item-art r-${rarity}`}>
            {art && artState !== "broken" && (
              <img src={art} alt="" hidden={artState !== "ok"} onLoad={() => setArtState("ok")} onError={() => setArtState("broken")} />
            )}
            {artState !== "ok" && <Silhouette kind={kind} tone={color} className="item-sil" />}
          </span>
          <div>
            <div>Nível do item <b>{it.itemLevel}</b></div>
            <div>
              Requer nível <b className={engine.buildLoaded && engine.charLevel && engine.charLevel > 1 && it.levelReq > engine.charLevel ? "bad" : ""}>{it.levelReq}</b>
              {engine.buildLoaded && engine.charLevel && engine.charLevel > 1 ? <span className="muted"> (você: {engine.charLevel})</span> : null}
            </div>
            {it.unidentified ? <div className="flag">Não identificado</div> : (
              <div className="muted small">
                {(engine.maxPrefixes - report.openPrefixes)}/{engine.maxPrefixes} prefixos · {(engine.maxSuffixes - report.openSuffixes)}/{engine.maxSuffixes} sufixos
              </div>
            )}
            {(it.corrupted || it.mirrored || it.sanctified) && (
              <div className="flag">{it.corrupted ? "Corrompido" : it.mirrored ? "Espelhado" : "Santificado"}</div>
            )}
          </div>
        </div>
        {!it.unidentified && (
          <section className="affixes">
            {rows("Prefix", report.openPrefixes)}
            <div className="affix-sep" />
            {rows("Suffix", report.openSuffixes)}
            {unknown.map((a, i) => <AffixRow key={`u${i}`} a={a} maxValue={maxValue} />)}
          </section>
        )}
        {!it.unidentified && !it.advancedCopy && (
          <section className="foot">Cópia simples: prefixos e sufixos foram deduzidos pelo texto. Com Ctrl+Alt+C a leitura é exata.</section>
        )}
      </div>
    </section>
  );
}

function AffixRow({ a, maxValue }: { a: OracleAffix; maxValue: number }) {
  const v = a.value ?? 0;
  const w = Math.min(100, (Math.abs(v) / maxValue) * 100);
  const side = a.type === "Prefix" ? "p" : a.type === "Suffix" ? "s" : "u";
  return (
    <div className={`affix ${a.fractured ? "fractured" : ""} ${a.desecrated ? "desecrated" : ""}`}>
      <span className={`side ${side}`} title={a.type ? SIDE_PT[a.type] : "Mod não identificado"}>{side === "u" ? "?" : side.toUpperCase()}</span>
      <div className="affix-main">
        <div className="affix-lines">{a.lines.map((l, i) => <div key={i}>{l}</div>)}</div>
        <div className="affix-meta">
          {a.tier ? <span className={`tier ${tierClass(a)}`} title="Tier na base (1 é o melhor)">T{a.tier}<small>/{a.tierCount}</small></span> : <span className="tier t-unknown">?</span>}
          {a.roll != null && (
            <span className="roll" title={`Rolagem dentro do tier: ${(a.roll * 100).toFixed(0)}%`}>
              <i style={{ width: `${a.roll * 100}%` }} />
            </span>
          )}
          {a.level != null && <span className="muted small">nível {a.level}</span>}
          {a.fractured && <span className="tag frac">fraturado</span>}
          {a.desecrated && <span className="tag des">profanado</span>}
        </div>
      </div>
      <div className={`affix-value ${v > 0.05 ? "pos" : v < -0.05 ? "neg" : "zero"}`} title={`DPS ${fmt(a.dpsPct)}% · vida efetiva ${fmt(a.ehpPct)}%`}>
        <b>{fmt(v)}</b>
        <span className="vbar"><i style={{ width: `${w}%` }} /></span>
      </div>
    </div>
  );
}

const TIP_ICON: Record<string, React.ReactNode> = {
  best: <Glyph.Rune />, max: <Glyph.Eye />, omen: <Glyph.Scroll />, target: <Glyph.Dps />,
  warn: <Glyph.Warning />, level: <Glyph.Warning />, divine: <Glyph.Rune />, skip: <Glyph.Close />,
};

function TipList({ tips }: { tips: Tip[] }) {
  if (!tips.length) return null;
  return (
    <section className="tips">
      <h3 className="col-title"><Glyph.Scroll /> Receita do Oráculo</h3>
      {tips.map((t, i) => (
        <article key={i} className={`tip k-${t.kind}`}>
          <span className="tip-icon">{TIP_ICON[t.kind] ?? <Glyph.Rune />}</span>
          <div>
            <h4>{t.title}</h4>
            <p>{t.detail}</p>
          </div>
        </article>
      ))}
    </section>
  );
}

function Targets({ targets, maxValue }: { targets: Target[]; maxValue: number }) {
  return (
    <section className="targets">
      <h3 className="col-title"><Glyph.Dps /> Mods que a sua build quer</h3>
      <div className="target-head muted small">
        <span />
        <Currency id="exalted" title="Chance com 1 Orbe Exaltado" />
        <Currency id="exalted" tier="greater" title="Chance com 1 Orbe Exaltado Maior" />
        <Currency id="exalted" tier="perfect" title="Chance com 1 Orbe Exaltado Perfeito" />
      </div>
      {targets.map((t) => (
        <div key={t.modId} className="target">
          <div className="target-name">
            <span className={`side ${t.side === "Prefix" ? "p" : "s"}`}>{t.side === "Prefix" ? "P" : "S"}</span>
            <span>{t.text}{t.orBetter && <span className="muted"> ou melhor</span>}</span>
            <span className="vbar mini"><i style={{ width: `${Math.min(100, (t.value / maxValue) * 100)}%` }} /></span>
          </div>
          <Chance p={t.pExalt} />
          <Chance p={t.pGreater} />
          <Chance p={t.pPerfect} />
        </div>
      ))}
    </section>
  );
}

function Chance({ p }: { p: number }) {
  const hot = p >= 0.15 ? "hot" : p >= 0.05 ? "warm" : "cold";
  return <span className={`chance ${hot}`}>{pct(p)}</span>;
}

const formatExalts = (cost: number) => cost.toFixed(cost < 10 ? 1 : 0);

function readCraftWallet(): Wallet {
  const read = (currency: keyof Wallet) => {
    const amount = Number(localStorage.getItem(`uo.wallet.${currency}`));
    return Number.isFinite(amount) && amount > 0 ? amount : 0;
  };
  return { divine: read("divine"), exalted: read("exalted"), chaos: read("chaos") };
}

function Strategies({ strategies, rates, buildLoaded, alreadyExcellent }: {
  strategies: Strategy[];
  rates: Pick<CraftReport, "divineEx" | "chaosEx">;
  buildLoaded: boolean;
  alreadyExcellent: boolean;
}) {
  const [sort, setSort] = useState<"excellent" | "value" | "improve" | "wallet">("value");
  const [wallet, setWallet] = useState(readCraftWallet);
  useEffect(() => {
    const refresh = () => setWallet(readCraftWallet());
    const onStorage = (event: StorageEvent) => {
      if (event.key == null || event.key.startsWith("uo.wallet.")) refresh();
    };
    window.addEventListener("storage", onStorage);
    window.addEventListener("focus", refresh);
    return () => {
      window.removeEventListener("storage", onStorage);
      window.removeEventListener("focus", refresh);
    };
  }, []);
  const walletEx = craftWalletEx(wallet, rates);
  const sorted = useMemo(() => {
    const rows = strategies.map((strategy) => ({
      strategy,
      budget: strategy.unpricedOmen ? null : craftBudget(walletEx, strategy),
    }));
    const value = (s: Strategy) => s.expectedDelta / Math.max(0.1, s.costEx);
    if (sort === "wallet") rows.sort((a, b) => (b.budget?.chance ?? -1) - (a.budget?.chance ?? -1));
    else if (sort === "excellent") rows.sort((a, b) => b.strategy.pExcellent - a.strategy.pExcellent);
    else if (sort === "improve") rows.sort((a, b) => b.strategy.pImprove - a.strategy.pImprove);
    else rows.sort((a, b) => value(b.strategy) - value(a.strategy));
    return rows;
  }, [strategies, sort, walletEx]);
  const lo = Math.min(...strategies.map((s) => s.p10));
  const hi = Math.max(...strategies.map((s) => s.p90));
  const pos = (v: number) => (hi > lo ? ((v - lo) / (hi - lo)) * 100 : 50);
  return (
    <section className="strategies panel">
      <div className="section-head">
        <h3>Caminhos de craft</h3>
        <span className="spacer" />
        <div className="seg">
          <button className={sort === "value" ? "on" : ""} onClick={() => setSort("value")}>Custo-benefício</button>
          <button className={sort === "excellent" ? "on" : ""} onClick={() => setSort("excellent")}>Excelente</button>
          <button className={sort === "improve" ? "on" : ""} onClick={() => setSort("improve")}>Melhorar</button>
          <button className={sort === "wallet" ? "on" : ""} onClick={() => setSort("wallet")}>Melhor chance com a carteira</button>
        </div>
      </div>
      {walletEx === 0 && <p className="muted small">Preencha a Carteira em Upgrades da build.</p>}
      <div className="strat-list">
        {sorted.map(({ strategy: s, budget }) => (
          <div key={s.id} className="strat">
            <div className="strat-title">
              <span className="orbs">
                {s.steps
                  .flatMap((l) => currencyOfStep(l).map((c) => ({ c, t: c === "exalted" || c === "chaos" || c === "regal" ? stepTier(l) : undefined })))
                  .slice(0, 4)
                  .map(({ c, t }, i) => <Currency key={i} id={c} tier={t} />)}
              </span>
              <div>
                <b>{s.title}</b>
                <span className="muted small">{s.steps.join(" → ")}</span>
              </div>
            </div>
            <Meter label="melhora" p={s.pImprove} cls="improve" />
            <Meter label="excelente" p={s.pExcellent} cls="excellent" />
            {buildLoaded && s.pUpgrade != null && <Meter label="upgrade" p={s.pUpgrade} cls="upgrade" />}
            <Meter label="piora" p={s.pWorse} cls="worse" />
            <div className="dist" title={`10% dos casos abaixo de ${s.p10.toFixed(1)}, metade abaixo de ${s.p50.toFixed(1)}, 90% abaixo de ${s.p90.toFixed(1)}`}>
              <span className="range" style={{ left: `${pos(s.p10)}%`, width: `${Math.max(1, pos(s.p90) - pos(s.p10))}%` }} />
              <span className="mid" style={{ left: `${pos(s.p50)}%` }} />
            </div>
            <div className="strat-cost">
              <Currency id="exalted" /> <b>{formatExalts(s.costEx)}</b>
              {s.unpricedOmen && <span className="muted small">Presságio sem cotação, fora do custo.</span>}
              {!alreadyExcellent && s.pExcellent < 1 && s.costToFinishEx != null && s.triesFor90 != null && (
                <span
                  className="finish muted small"
                  title={`Custos médios. ${s.triesFor90 === 1 ? "Uma tentativa já dá pelo menos 90% de chance." : `${s.triesFor90} tentativas dão pelo menos 90% de chance de um excelente.`}`}
                >
                  até excelente ≈ {formatExalts(s.costToFinishEx)} ex em orbes
                  {s.totalToFinishEx == null ? " (sem incluir a base)" : s.totalToFinishEx !== s.costToFinishEx && (
                    <> · {formatExalts(s.totalToFinishEx)} ex com reposições</>
                  )}
                  {" · "}{s.triesFor90} {s.triesFor90 === 1 ? "tentativa" : "tentativas"} p/ 90%
                </span>
              )}
              {s.pLevelRisk != null && s.pLevelRisk >= 0.01 && (
                <span className="lvl-risk" title={`Pode exigir até nível ${s.maxLevelReq}`}>
                  <Glyph.Warning /> nível {s.maxLevelReq} ({pct(s.pLevelRisk)})
                </span>
              )}
            </div>
            {walletEx > 0 && budget && (
              <span className="muted small" style={{ gridColumn: "1 / -1" }}>
                Com sua carteira: {budget.attempts.toLocaleString("pt-BR")} {budget.attempts === 1 ? "tentativa" : "tentativas"}, {pct(budget.chance)} de chance
                {budget.unpricedBase && " (só moedas, base sem cotação)"}
              </span>
            )}
          </div>
        ))}
      </div>
    </section>
  );
}

function Meter({ label, p, cls }: { label: string; p: number; cls: string }) {
  return (
    <div className={`meter ${cls}`}>
      <span className="mbar"><i style={{ width: `${p * 100}%` }} /></span>
      <span className="mval">{pct(p)}</span>
      <span className="mlbl">{label}</span>
    </div>
  );
}
