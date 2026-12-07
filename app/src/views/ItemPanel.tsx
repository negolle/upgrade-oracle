import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  SLOT_PT, list,
  type OracleResult, type OracleState, type PriceCheck, type PriceState,
} from "../lib/oracle";
import { fmtPrice, ago, SOURCE_LABEL } from "../lib/price";
import { CURRENCY_LABELS } from "../lib/format";
import { fmtCountdown } from "../lib/wait";
import { OracleReport, Currency } from "./OracleReport";
import { WaystonePanel } from "./Waystone";
import { Glyph, Sigil } from "../ui/icons";

type Reading = Exclude<OracleState, { status: "idle" }>;

/**
 * Everything about one item in one place: what it is worth, whether it beats what you wear,
 * what crafting can do with it, and a search for similar items. The price and the analysis
 * load side by side and each part fills in when it is ready.
 */
export function ItemPanel({ state, compact }: { state: Reading; compact?: boolean }) {
  if (state.waystone) return <WaystonePanel check={state.waystone} compact={compact} />;
  return <ItemPanelBody state={state} compact={compact} />;
}

function ItemPanelBody({ state, compact }: { state: Reading; compact?: boolean }) {
  const result = state.result;
  const price = state.price;
  const p = price.status === "done" ? price.price : null;
  const isCurrency = p?.kind === "currency";
  // A currency item has no analysis; its error is expected and not worth showing.
  const analysisError = state.status === "error" && !isCurrency ? state.message : null;

  if (state.status === "error" && price.status === "error" && !result) {
    const read = state.source ? readCopy(state.source) : null;
    if (!read) {
      return (
        <div className="overlay-wait">
          <div className="note bad"><Glyph.Warning /> {state.message}</div>
        </div>
      );
    }
    return (
      <div className={`item-panel ${compact ? "compact" : ""}`}>
        <div className="note bad"><Glyph.Warning /> {state.message}</div>
        <ReadItem item={read} />
      </div>
    );
  }

  return (
    <div className={`item-panel ${compact ? "compact" : ""}`}>
      <section className="summary">
        <PriceCard price={price} />
        {!isCurrency && <EquipCard state={state} />}
        {!isCurrency && <CraftCard state={state} />}
      </section>

      <Advice result={result} price={p} loading={state.status === "reading" || price.status === "loading" || price.status === "waiting"} />

      <PriceDetails price={price} />

      {analysisError && <div className="note bad"><Glyph.Warning /> {analysisError}</div>}
      {result && result.engine.buildLoaded && result.engine.current && <EquipDetails result={result} />}
      {result?.report && <OracleReport result={result} compact={compact} hideCompare />}
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// Summary cards

function Card({ label, children, cls = "" }: { label: string; children: React.ReactNode; cls?: string }) {
  return (
    <div className={`sum-card ${cls}`}>
      <span className="sum-k">{label}</span>
      {children}
    </div>
  );
}

const Loading = ({ text }: { text: string }) => (
  <>
    <span className="sum-v shimmer">···</span>
    <span className="sum-s muted">{text}</span>
  </>
);

function PriceCard({ price }: { price: PriceState }) {
  if (price.status === "loading") return <Card label="Preço"><Loading text="consultando…" /></Card>;
  if (price.status === "waiting")
    return <Card label="Preço"><Loading text={`limite do trade da GGG (seu IP): volta em ${fmtCountdown(price.seconds)}`} /></Card>;
  if (price.status === "error" || price.status === "skipped")
    return (
      <Card label="Preço" cls="off">
        <span className="sum-v">–</span>
        <span className="sum-s muted" title={price.status === "error" ? price.message : undefined}>sem preço</span>
      </Card>
    );
  const p = price.price;
  const div = p.divineInExalted;
  const sub =
    p.kind === "currency"
      ? p.stack && p.stack > 1 ? `${p.stack.toLocaleString("pt-BR")} × ${fmtPrice(p.unit, div)}` : "poe.ninja"
      : p.source === "trade"
        ? p.total != null ? `${p.total.toLocaleString("pt-BR")} parecido${p.total === 1 ? "" : "s"} à venda` : "trade"
        : SOURCE_LABEL[p.source] ?? p.source;
  return (
    <Card label="Preço" cls={`conf-${p.confidence === "alta" ? "high" : p.confidence === "média" ? "mid" : "low"}`}>
      <span className="sum-v gold" title={p.estimate != null ? `${p.estimate.toFixed(1)} ex` : undefined}>
        {p.estimate != null ? `~${fmtPrice(p.estimate, div)}` : "sem anúncios"}
      </span>
      <span className="sum-s muted">{sub}</span>
    </Card>
  );
}

function mainGains(r: OracleResult): string[] {
  const c = r.engine.current;
  if (!c) return [];
  const d = c.diff ?? {};
  const out: string[] = [];
  const sg = (v: number, dig = 0, suf = "") => `${v > 0 ? "+" : "−"}${Math.abs(v).toFixed(dig).replace(".", ",")}${suf}`;
  if (Math.abs(c.dpsPct) >= 0.1) out.push(`${sg(c.dpsPct, 1, "%")} DPS`);
  if (Math.abs(d.MovementSpeedMod ?? 0) >= 0.005) out.push(`${sg((d.MovementSpeedMod ?? 0) * 100, 0, "%")} velocidade`);
  if (Math.abs(d.Life ?? 0) >= 1) out.push(`${sg(d.Life!)} vida`);
  if (Math.abs(d.EnergyShield ?? 0) >= 1) out.push(`${sg(d.EnergyShield!)} escudo`);
  const res = resistDiff(r);
  if (Math.abs(res) >= 1) out.push(`${sg(res, 0, "%")} resistências`);
  if (!out.length && Math.abs(c.ehpPct) >= 0.1) out.push(`${sg(c.ehpPct, 1, "%")} vida efetiva`);
  return out;
}

const resistDiff = (r: OracleResult) => {
  const d = r.engine.current?.diff ?? {};
  return (d.FireResist ?? 0) + (d.ColdResist ?? 0) + (d.LightningResist ?? 0);
};

function EquipCard({ state }: { state: Reading }) {
  const r = state.result;
  if (!r) {
    if (state.status === "error") return <Card label="Equipar?" cls="off"><span className="sum-v">–</span><span className="sum-s muted">sem análise</span></Card>;
    return <Card label="Equipar?"><Loading text="simulando no PoB…" /></Card>;
  }
  const c = r.engine.current;
  if (r.engine.item.unidentified)
    return (
      <Card label="Equipar?" cls="off">
        <span className="sum-v">–</span>
        <span className="sum-s muted">não identificado</span>
      </Card>
    );
  if (!r.engine.buildLoaded || !c)
    return (
      <Card label="Equipar?" cls="off">
        <span className="sum-v">–</span>
        <span className="sum-s muted">importe a build</span>
      </Card>
    );
  const better = c.gain > 0.5;
  const worse = c.gain < -0.5;
  const blocked = list(c.warnings);
  // Better on paper, but the character can't use it yet: say so instead of "Melhor".
  if (better && blocked.length)
    return (
      <Card label="Equipar?" cls="">
        <span className="sum-v">Ainda não</span>
        <span className="sum-s">{blocked[0]}</span>
      </Card>
    );
  return (
    <Card label="Equipar?" cls={better ? "good" : worse ? "bad" : ""}>
      <span className="sum-v">{better ? "Melhor" : worse ? "Pior" : "Parecido"}</span>
      <span className="sum-s">{mainGains(r).slice(0, 2).join(" · ") || "quase igual ao seu"}</span>
    </Card>
  );
}

function CraftCard({ state }: { state: Reading }) {
  const r = state.result;
  if (!r) {
    if (state.status === "error") return <Card label="Craft" cls="off"><span className="sum-v">–</span><span className="sum-s muted">sem análise</span></Card>;
    return <Card label="Craft"><Loading text="simulando moedas…" /></Card>;
  }
  if (!r.report)
    return (
      <Card label="Craft" cls="off">
        <span className="sum-v">–</span>
        <span className="sum-s muted">{r.engine.item.rarity === "UNIQUE" ? "único: sem craft" : "não aceita moedas"}</span>
      </Card>
    );
  if (r.engine.item.unidentified)
    return (
      <Card label="Craft" cls="off">
        <span className="sum-v">–</span>
        <span className="sum-s muted">identifique antes</span>
      </Card>
    );
  const best = r.report.tips.find((t) => t.kind === "best");
  return (
    <Card label="Craft" cls={`v-${r.report.verdictKind}`}>
      <span className="sum-v">Nota {r.report.grade.toFixed(0)}</span>
      <span className="sum-s">{best ? best.title.replace("Melhor custo-benefício: ", "") : r.report.promising ? "dá para melhorar" : "não compensa"}</span>
    </Card>
  );
}

// ---------------------------------------------------------------------------------------------
// What to do with it

type Option = { key: string; title: string; detail: string; score: number };

function Advice({ result, price, loading }: { result?: OracleResult; price: PriceCheck | null; loading: boolean }) {
  const opts: Option[] = [];
  const div = price?.divineInExalted ?? null;
  const ex = price?.estimate ?? null;
  const c = result?.engine.buildLoaded ? result.engine.current : undefined;
  const slot = result?.engine.slot ? SLOT_PT[result.engine.slot] ?? result.engine.slot : "";

  if (price?.kind === "currency") {
    opts.push({
      key: "sell",
      title: ex != null ? `Vale ~${fmtPrice(ex, div)}` : "Sem preço no poe.ninja ainda",
      detail: price.stack && price.stack > 1 ? `${price.stack.toLocaleString("pt-BR")} unidades a ${fmtPrice(price.unit, div)} cada.` : "Cotação da liga no poe.ninja.",
      score: 10,
    });
  }
  if (c && c.gain > 0.5) {
    const blocked = list(c.warnings);
    opts.push({
      key: "equip",
      title: blocked.length ? `Guardar para equipar${slot ? ` (${slot.toLowerCase()})` : ""}` : `Equipar${slot ? ` (${slot.toLowerCase()})` : ""}`,
      detail:
        `Melhor que ${result?.engine.equipped?.name ?? "o que você usa"}: ${mainGains(result!).join(", ")}.` +
        (blocked.length ? ` Mas ${blocked.join(" e ")}.` : "") +
        (resistDiff(result!) <= -10 ? " Cuidado: confira se as resistências continuam no teto." : ""),
      // Usable now beats selling; usable later only beats what is worth little.
      score: blocked.length ? 30 + Math.min(c.gain, 10) : 100 + c.gain,
    });
  }
  if (ex != null && price?.kind !== "currency") {
    const worth = ex >= 5;
    opts.push({
      key: "sell",
      title: worth ? `Vender por ~${fmtPrice(ex, div)}` : `Vale pouco (~${fmtPrice(ex, div)})`,
      detail:
        price?.kind === "item"
          ? `Preço dos itens parecidos mais baratos${price.low != null && price.high != null && price.high > price.low ? ` (${fmtPrice(price.low, div)} a ${fmtPrice(price.high, div)})` : ""}.`
          : "Preço do poe.ninja para este único.",
      score: worth ? 50 + Math.log10(ex) : 1,
    });
  }
  // Resale: a copy listed well below the rest, or the trade and the exchange disagreeing.
  const flip = price?.flip;
  if (flip && price?.kind !== "currency" && (flip.resaleProfitEx != null || flip.lines.length > 1)) {
    const profit = flip.resaleProfitEx;
    opts.push({
      key: "flip",
      title: profit != null ? `Revender: lucro de ~${fmtPrice(profit, div)}` : "Dá para lucrar na diferença",
      detail: flip.lines.slice(1).join(" "),
      score: profit != null && profit >= 5 ? 45 + Math.log10(profit) : 20,
    });
  }
  const best = result?.report?.tips.find((t) => t.kind === "best");
  if (result?.report?.promising && best) {
    opts.push({ key: "craft", title: best.title.replace("Melhor custo-benefício", "Craftar"), detail: best.detail, score: 40 });
  }
  if (!loading && !opts.some((o) => o.score > 5)) {
    // "Leave it" only when each of its reasons was checked: a price that failed or a build
    // never compared is no evidence that the item is worth nothing.
    const unchecked = [
      ex == null && "o preço",
      !c && (result?.engine.buildLoaded ? "a comparação com a sua build" : "a comparação com a sua build (importe a build)"),
      // Único não tem relatório de craft por desenho: não é algo que faltou conferir.
      !result?.report && result?.engine.item.rarity !== "UNIQUE" && "o craft",
    ].filter((x): x is string => !!x);
    opts.push(
      unchecked.length
        ? {
            key: "skip",
            title: "Avaliação incompleta",
            detail: `Não deu para conferir ${unchecked.join(", ")}: veja isso antes de deixar o item para trás.`,
            score: 0,
          }
        : {
            key: "skip",
            title: "Pode deixar para trás",
            detail: "Não melhora a sua build, o craft não compensa e o trade paga pouco.",
            score: 0,
          },
    );
  }
  if (!opts.length) return null;
  opts.sort((a, b) => b.score - a.score);
  const ICON: Record<string, React.ReactNode> = {
    equip: <Glyph.Ehp />, sell: <Currency id="exalted" />, craft: <Glyph.Rune />, skip: <Glyph.Close />, flip: <Currency id="divine" />,
  };
  return (
    <section className="advice">
      <h3 className="col-title">O que fazer com ele</h3>
      {opts.map((o, i) => (
        <article key={o.key + i} className={`adv ${i === 0 ? "top" : ""} k-${o.key}`}>
          <span className="adv-ic">{ICON[o.key]}</span>
          <div>
            <h4>{o.title}</h4>
            <p>{o.detail}</p>
          </div>
        </article>
      ))}
      {loading && <p className="muted small adv-wait">Ainda chegando: {opts.length ? "a lista pode mudar." : ""}</p>}
    </section>
  );
}

// ---------------------------------------------------------------------------------------------
// Price details and the similar-items search

function PriceDetails({ price }: { price: PriceState }) {
  const [opening, setOpening] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  if (price.status === "error") return <div className="note warn"><Glyph.Warning /> Sem preço: {price.message}</div>;
  if (price.status !== "done") return null;
  const p = price.price;
  const div = p.divineInExalted;
  const canSearch = !!(p.tradeUrl || p.search);

  async function openSearch() {
    setErr(null);
    try {
      if (p.tradeUrl) return void (await openUrl(p.tradeUrl));
      setOpening(true);
      const url = await invoke<string>("trade_search_url", { body: p.search });
      await openUrl(url);
    } catch (e) {
      setErr(String(e));
    } finally {
      setOpening(false);
    }
  }

  return (
    <section className="price-detail">
      {p.listings.length > 0 && (
        <div className="listings" title="Os mais baratos entre os parecidos, em ordem">
          {p.listings.slice(0, 8).map((l, i) => (
            <span key={i} className="lst">
              {l.amount.toLocaleString("pt-BR", { maximumFractionDigits: 2 })}
              <Currency id={l.currency} title={CURRENCY_LABELS[l.currency] ?? l.currency} />
            </span>
          ))}
        </div>
      )}
      {p.mods.length > 0 && (
        <p className="muted small">
          Parecidos = {p.wide ? "qualquer base do mesmo tipo" : "mesma base"} com {p.relaxed ? "quase todos os" : "os mesmos"} mods, a partir
          de {p.relaxed ? "80" : "90"}% dos valores deste: {p.mods.join(" · ")}.
        </p>
      )}
      {p.notes.filter((n) => !(p.wide && n.startsWith("Poucos desta base"))).map((n) => <p key={n} className="muted small">{n}</p>)}
      <div className="row">
        {canSearch && (
          <button className="btn small" onClick={openSearch} disabled={opening}>
            <Glyph.External /> {opening ? "Abrindo…" : "Buscar parecidos no trade"}
          </button>
        )}
        <span className="muted small">
          {p.league} · confiança {p.confidence || "–"}
          {p.pricesUpdated ? ` · cotação ${SOURCE_LABEL[p.source] === "trade" ? "do poe.ninja" : ""} ${ago(p.pricesUpdated)}` : ""}
          {div ? ` · 1 div = ${Math.round(div)} ex` : ""}
        </span>
      </div>
      {err && <span className="error small">{err}</span>}
    </section>
  );
}

// ---------------------------------------------------------------------------------------------
// Is it worth equipping?

const ROWS: { key: string; label: string; pct?: boolean; scale?: number; cls?: string }[] = [
  { key: "Life", label: "Vida", cls: "life" },
  { key: "EnergyShield", label: "Escudo de energia", cls: "es" },
  { key: "Mana", label: "Mana" },
  { key: "Spirit", label: "Espírito" },
  { key: "Armour", label: "Armadura" },
  { key: "Evasion", label: "Evasão" },
  { key: "FireResist", label: "Res. fogo", pct: true, cls: "fire" },
  { key: "ColdResist", label: "Res. frio", pct: true, cls: "cold" },
  { key: "LightningResist", label: "Res. raio", pct: true, cls: "lightning" },
  { key: "ChaosResist", label: "Res. caos", pct: true, cls: "chaos" },
  { key: "MovementSpeedMod", label: "Velocidade", pct: true, scale: 100 },
  { key: "Str", label: "Força" },
  { key: "Dex", label: "Destreza" },
  { key: "Int", label: "Inteligência" },
];

function EquipDetails({ result }: { result: OracleResult }) {
  const c = result.engine.current!;
  const d = c.diff ?? {};
  const sg = (v: number, dig = 0, suf = "") => `${v > 0 ? "+" : "−"}${Math.abs(v).toFixed(dig).replace(".", ",")}${suf}`;
  const rows = ROWS.map((r) => ({ ...r, v: (d[r.key] ?? 0) * (r.scale ?? 1) })).filter((r) => Math.abs(r.v) >= (r.pct ? 0.5 : 1));
  return (
    <section className="equip-detail">
      <h3 className="col-title">
        Trocando {result.engine.equipped ? <>pelo <b>{result.engine.equipped.name}</b></> : "pelo que você usa"}
        {result.engine.slot ? ` (${(SLOT_PT[result.engine.slot] ?? result.engine.slot).toLowerCase()})` : ""}
      </h3>
      <div className="eq-grid">
        {Math.abs(c.dpsPct) >= 0.05 && (
          <span className={`eq ${c.dpsPct > 0 ? "good" : "bad"}`}><Glyph.Dps /> <b>{sg(c.dpsPct, 1, "%")}</b> DPS</span>
        )}
        <span className={`eq ${c.ehpPct > 0.05 ? "good" : c.ehpPct < -0.05 ? "bad" : ""}`}><Glyph.Ehp /> <b>{sg(c.ehpPct, 1, "%")}</b> vida efetiva</span>
        {rows.map((r) => (
          <span key={r.key} className={`eq ${r.cls ?? ""} ${r.v > 0 ? "good" : "bad"}`}>
            <b>{sg(r.v, 0, r.pct ? "%" : "")}</b> {r.label}
          </span>
        ))}
      </div>
    </section>
  );
}

// ---------------------------------------------------------------------------------------------
// What was read, when neither the price nor the analysis came back

type ReadCopy = { names: string[]; kind: string | null; rarity: string | null; lines: string[] };

const LABELS = /^(Classe do Item|Item Class|Raridade|Rarity|Nível do Item|Item Level|Requer|Requires|Requisitos|Requirements|Qualidade|Quality|Encaixes|Sockets):/;

/** The name, class and mod lines of a copied item (any language), without separators and labels. */
export function readCopy(text: string): ReadCopy | null {
  const all = text.replace(/\r/g, "").split("\n").map((l) => l.trim());
  const sep = all.indexOf("--------");
  if (sep < 0) return null;
  const head = all.slice(0, sep);
  const kind = head.find((l) => /^(Classe do Item|Item Class):/.test(l))?.replace(/^[^:]+:\s*/, "") ?? null;
  const rarity = head.find((l) => /^(Raridade|Rarity):/.test(l))?.replace(/^[^:]+:\s*/, "") ?? null;
  const names = head.filter((l) => l && !LABELS.test(l));
  const lines = all
    .slice(sep + 1)
    .filter((l) => l && l !== "--------" && !LABELS.test(l) && !l.startsWith("{") && !l.startsWith("("));
  if (!names.length) return null;
  return { names, kind, rarity, lines };
}

const RARITY_CLASS: Record<string, string> = {
  "Mágico": "magic", Magic: "magic", Raro: "rare", Rare: "rare", "Único": "unique", Unique: "unique",
};

function ReadItem({ item }: { item: ReadCopy }) {
  return (
    <section className="read-item">
      <span className="sum-k">O que foi lido</span>
      <div className={`read-name ${RARITY_CLASS[item.rarity ?? ""] ?? ""}`}>
        {item.names.map((n) => <b key={n}>{n}</b>)}
        {item.kind && <span className="muted">{item.kind}</span>}
      </div>
      {item.lines.length > 0 && (
        <ul>
          {item.lines.map((l, i) => <li key={i}>{l}</li>)}
        </ul>
      )}
    </section>
  );
}

/** Shown while nothing came back yet. */
export function ItemPanelWaiting() {
  return (
    <div className="overlay-wait">
      <Sigil className="oracle-sigil reading" />
      <span className="muted">Lendo o item, buscando o preço e simulando na sua build…</span>
    </div>
  );
}
