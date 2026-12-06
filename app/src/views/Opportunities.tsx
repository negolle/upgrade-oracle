import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { artUrl, currencyArt, useArt } from "../lib/art";
import {
  CATEGORIES, KIND_LABEL, KIND_SHORT, fmtEx, loadOptions, num, saveOptions,
  type BulkItem, type Deal, type FlipEvent, type FlipKind, type FlipOptions, type Opportunity,
} from "../lib/flip";
import { CURRENCY_LABELS } from "../lib/format";
import { Glyph, Silhouette } from "../ui/icons";

type Filter = "all" | FlipKind;
type FoundOpportunity = Opportunity & { divineEx: number | null };
type Scan = {
  league: string;
  source: { source: string; divineEx: number | null } | null;
  found: Record<string, FoundOpportunity>;
};

export function Opportunities({ leagues, league, setLeague }: { leagues: string[]; league: string; setLeague: (l: string) => void }) {
  const [opts, setOpts] = useState(loadOptions);
  const [catalog, setCatalog] = useState<BulkItem[]>([]);
  const [running, setRunning] = useState(false);
  const [status, setStatus] = useState<{ message: string; checked: number; total: number } | null>(null);
  const [waiting, setWaiting] = useState<number | null>(null);
  const [nextIn, setNextIn] = useState<number | null>(null);
  const [scan, setScan] = useState<Scan | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [filter, setFilter] = useState<Filter>("all");
  const [pin, setPin] = useState("");
  const [copied, setCopied] = useState<string | null>(null);

  useEffect(() => saveOptions(opts), [opts]);
  useEffect(() => {
    invoke<BulkItem[]>("flip_catalog").then(setCatalog).catch(() => {});
  }, []);

  useEffect(() => {
    const un = listen<FlipEvent>("flip", ({ payload: e }) => {
      switch (e.kind) {
        case "started":
          setScan((s) => s && { ...s, source: { source: e.source, divineEx: e.divineEx }, found: {} });
          setNextIn(null);
          break;
        case "status":
          setWaiting(null);
          setStatus({ message: e.message, checked: e.checked, total: e.total });
          break;
        case "waiting":
          setWaiting(e.seconds);
          break;
        case "found":
          setScan((s) => s?.source ? {
            ...s,
            found: { ...s.found, [e.opportunity.key]: { ...e.opportunity, divineEx: s.source.divineEx } },
          } : s);
          break;
        case "error":
          setError(e.message);
          break;
        case "roundDone":
          setWaiting(null);
          setNextIn(e.nextIn);
          break;
        case "done":
          setRunning(false);
          setWaiting(null);
          setNextIn(null);
          break;
      }
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  // Count down the waits shown to the user.
  useEffect(() => {
    if (!waiting) return;
    const t = setTimeout(() => setWaiting((w) => (w && w > 1 ? w - 1 : null)), 1000);
    return () => clearTimeout(t);
  }, [waiting]);
  useEffect(() => {
    if (!nextIn) return;
    const t = setTimeout(() => setNextIn((w) => (w && w > 1 ? w - 1 : null)), 1000);
    return () => clearTimeout(t);
  }, [nextIn]);

  async function start() {
    setError(null);
    setStatus(null);
    setFilter("all");
    setScan({ league, source: null, found: {} });
    const options: FlipOptions = { ...opts, league };
    try {
      setRunning(true);
      await invoke("start_flip", { options });
    } catch (e) {
      setRunning(false);
      setError(String(e));
    }
  }

  async function copy(text: string, key: string) {
    try {
      await invoke("copy_text", { text });
      setCopied(key);
      setTimeout(() => setCopied((c) => (c === key ? null : c)), 2500);
    } catch (e) {
      setError(String(e));
    }
  }

  const set = <K extends keyof typeof opts>(k: K, v: (typeof opts)[K]) => setOpts((o) => ({ ...o, [k]: v }));
  const toggleCat = (c: string) =>
    set("categories", opts.categories.includes(c) ? opts.categories.filter((x) => x !== c) : [...opts.categories, c]);
  const byId = useMemo(() => Object.fromEntries(catalog.map((i) => [i.id, i])), [catalog]);
  const byName = useMemo(() => Object.fromEntries(catalog.map((i) => [i.name.toLowerCase(), i])), [catalog]);
  function addPin() {
    const item = byName[pin.trim().toLowerCase()];
    if (item && !opts.pinned.includes(item.id)) set("pinned", [...opts.pinned, item.id]);
    setPin("");
  }

  // A busca fica presa à liga em que começou: trocar de liga em outro lugar não apaga os
  // resultados nem faz os eventos da busca em andamento serem ignorados.
  const currentScan = scan;
  const found = currentScan?.found;
  const list = useMemo(() => Object.values(found ?? {}).sort((a, b) => b.profitEx - a.profitEx), [found]);
  const counts = useMemo(() => {
    const c: Partial<Record<FlipKind, number>> = {};
    for (const o of list) c[o.kind] = (c[o.kind] ?? 0) + 1;
    return c;
  }, [list]);
  const activeFilter = filter !== "all" && counts[filter] ? filter : "all";
  const shown = list.filter((o) => activeFilter === "all" || o.kind === activeFilter);
  const kinds = (Object.keys(KIND_SHORT) as FlipKind[]).filter((k) => counts[k]);
  const source = currentScan?.source;
  const divineEx = source?.divineEx ?? null;

  return (
    <div className="flip">
      <section className="panel flip-setup">
        <header className="panel-head">
          <h3>Oportunidades de lucro</h3>
          <span className="muted">itens anunciados abaixo do valor, para comprar e revender</span>
        </header>

        <div className="flip-fields">
          <label className="field">
            <span className="field-label">Liga</span>
            <select value={league} onChange={(e) => setLeague(e.target.value)} disabled={running}>
              {leagues.map((l) => (
                <option key={l}>{l}</option>
              ))}
            </select>
          </label>
          <NumField label="Lucro mínimo" suffix="ex" value={opts.minProfitEx} onChange={(v) => set("minProfitEx", v)} disabled={running} />
          <NumField label="Margem mínima" suffix="%" value={opts.minMarginPct} onChange={(v) => set("minMarginPct", v)} disabled={running} />
          <NumField
            label="Gastar no máximo"
            suffix="ex"
            value={opts.budgetEx}
            onChange={(v) => set("budgetEx", v)}
            disabled={running}
            hint="0 = sem limite"
          />
        </div>

        <div className="flip-cats">
          <span className="field-label">O que vigiar</span>
          <div className="chips">
            {CATEGORIES.map(([id, label]) => (
              <button
                key={id}
                className={`chip ${opts.categories.includes(id) ? "on" : ""}`}
                onClick={() => toggleCat(id)}
                disabled={running}
              >
                {label}
              </button>
            ))}
            <button className={`chip ${opts.uniques ? "on" : ""}`} onClick={() => set("uniques", !opts.uniques)} disabled={running}>
              Únicos
            </button>
          </div>
        </div>

        <div className="flip-pins">
          <span className="field-label">Sempre conferir</span>
          <div className="chips">
            {opts.pinned.map((id) => (
              <span key={id} className="chip on pinned">
                {byId[id]?.art && <img src={artUrl(byId[id].art) ?? ""} alt="" onError={hide} />}
                {byId[id]?.name ?? id}
                <button aria-label="Tirar" onClick={() => set("pinned", opts.pinned.filter((x) => x !== id))} disabled={running}>
                  <Glyph.Close />
                </button>
              </span>
            ))}
            <span className="pin-add">
              <input
                list="flip-catalog"
                value={pin}
                placeholder="Adicionar item (ex.: Presságio do Desbaste)"
                onChange={(e) => setPin(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && addPin()}
                disabled={running}
              />
              <datalist id="flip-catalog">
                {catalog.map((i) => (
                  <option key={i.id} value={i.name} />
                ))}
              </datalist>
            </span>
          </div>
        </div>

        <div className="ritual-go">
          {running || status ? (
            <div className={`progress ${running ? "live" : ""}`}>
              <div className="pbar">
                <i style={{ width: `${status && status.total ? (status.checked / status.total) * 100 : 0}%` }} />
              </div>
              <span className="ptext">
                {waiting ? (
                  <><Glyph.Hourglass className="spin-slow" /> Aguardando {waiting}s pelo limite do trade…</>
                ) : nextIn ? (
                  <><Glyph.Hourglass className="spin-slow" /> Próxima rodada em {Math.ceil(nextIn / 60)} min</>
                ) : running && status ? (
                  <><span className="pulse-dot" /> {cap(status.message)}</>
                ) : running ? (
                  <><span className="pulse-dot" /> Lendo preços de referência…</>
                ) : (
                  <>Rodada concluída: {list.length} oportunidade{list.length === 1 ? "" : "s"}</>
                )}
              </span>
              <span className="pcount">{status ? `${status.checked}/${status.total}` : ""}</span>
            </div>
          ) : (
            <span className="muted small go-hint">
              O app confere o trade devagar, no ritmo que o site permite, e nunca compra nem manda mensagem sozinho.
            </span>
          )}
          <label className="keep" title="Começa uma nova rodada a cada 5 minutos até você parar">
            <input
              type="checkbox"
              checked={opts.repeatMinutes > 0}
              onChange={(e) => set("repeatMinutes", e.target.checked ? 5 : 0)}
              disabled={running}
            />
            Ficar de olho
          </label>
          {running ? (
            <button className="btn danger" onClick={() => invoke("stop_flip")}>Parar</button>
          ) : (
            <button className="btn primary" onClick={start} disabled={!league || (!opts.categories.length && !opts.uniques && !opts.pinned.length)}>
              <Glyph.Eye /> Procurar oportunidades
            </button>
          )}
        </div>
        {source && (
          <p className="muted small flip-source">
            Liga da busca: <b>{currentScan?.league}</b> · Preços de referência: <b>{source.source}</b>
            {divineEx ? <> · 1 div = {num(divineEx)} ex</> : null}
          </p>
        )}
        {error && <span className="error">{error}</span>}
      </section>

      <section className="panel flip-list">
        <header className="panel-head">
          <h3>Oportunidades</h3>
          <span className="muted">ordenadas pelo lucro</span>
          <span className="spacer" />
          {list.length > 0 && !running && (
            <button className="link" onClick={() => setScan((s) => s && { ...s, found: {} })}>Limpar</button>
          )}
        </header>
        {list.length > 0 && (
          <nav className="subtabs" role="tablist">
            <button role="tab" aria-selected={activeFilter === "all"} className={activeFilter === "all" ? "on" : ""} onClick={() => setFilter("all")}>
              Todas <span className="n">{list.length}</span>
            </button>
            {kinds.map((k) => (
              <button key={k} role="tab" aria-selected={activeFilter === k} className={activeFilter === k ? "on" : ""} onClick={() => setFilter(k)}>
                {KIND_SHORT[k]} <span className="n">{counts[k]}</span>
              </button>
            ))}
          </nav>
        )}
        {shown.length > 0 ? (
          <ol className="results">
            {shown.map((o, i) => (
              <OppRow key={o.key} o={o} top={i === 0 && activeFilter === "all"} divineEx={o.divineEx} copied={copied} onCopy={copy} />
            ))}
          </ol>
        ) : (
          <div className="flip-empty">
            <div className="scry-orb" />
            <span className="muted">
              {running
                ? "Conferindo o trade. As oportunidades aparecem aqui conforme chegam."
                : "Nenhuma oportunidade ainda. Escolha o que vigiar e clique em Procurar."}
            </span>
          </div>
        )}
        <p className="muted small hint">
          Preço baixo pode ser isca ou erro de digitação: confira o item antes de pagar. Lucro calculado com 5% de folga para a
          taxa e a variação da Casa de Câmbio.
        </p>
      </section>
    </div>
  );
}

/** Images come from RePoE; a missing one just disappears instead of showing a broken icon. */
const hide = (e: React.SyntheticEvent<HTMLImageElement>) => {
  e.currentTarget.style.visibility = "hidden";
};

function cap(s: string) {
  return s.charAt(0).toUpperCase() + s.slice(1);
}

export function NumField({
  label, suffix, value, onChange, disabled, hint,
}: { label: string; suffix: string; value: number; onChange: (v: number) => void; disabled?: boolean; hint?: string }) {
  return (
    <label className="field num-field">
      <span className="field-label">{label}{hint && <i>{hint}</i>}</span>
      <span className="num-input">
        <input
          type="number"
          min={0}
          value={value}
          onChange={(e) => onChange(Math.max(0, +e.target.value || 0))}
          disabled={disabled}
        />
        <span>{suffix}</span>
      </span>
    </label>
  );
}

function Money({ ex, divineEx, big }: { ex: number; divineEx: number | null; big?: boolean }) {
  const f = fmtEx(ex, divineEx);
  return (
    <span className={`money ${big ? "big" : ""}`}>
      <b>{f.amount}</b>
      <img className="cur" src={currencyArt(f.cur) ?? ""} alt="" onError={hide} />
      <span className="pc">{CURRENCY_LABELS[f.cur]}</span>
    </span>
  );
}

function Amount({ amount, currency, names }: { amount: number; currency: string; names: Record<string, string> }) {
  const art = currencyArt(currency);
  const label = CURRENCY_LABELS[currency] ?? names[currency] ?? currency;
  return (
    <span className="amt">
      <b>{num(amount, 2)}</b> {art ? <img src={art} alt="" onError={hide} /> : null}
      {label}
    </span>
  );
}

const STATUS_LABEL: Record<string, string> = { online: "online", afk: "ausente", offline: "offline" };

function OppRow({
  o, top, divineEx, copied, onCopy,
}: {
  o: Opportunity;
  top: boolean;
  divineEx: number | null;
  copied: string | null;
  onCopy: (text: string, key: string) => void;
}) {
  const uniqueArt = useArt({ name: o.name, base: o.baseType ?? "", rarity: "unique" });
  const art = o.kind === "unique" ? uniqueArt : artUrl(o.art);
  const names = { [o.itemId]: o.name };
  return (
    <li className={`up opp k-${o.kind} ${o.kind === "unique" ? "r-unique" : ""} ${top ? "top" : ""}`}>
      <span className="up-art">{art ? <img src={art} alt="" draggable={false} onError={hide} /> : <Silhouette kind="ring" empty />}</span>
      <span className="up-id">
        <span className="up-slot">
          {KIND_LABEL[o.kind]}
          {top && <em className="crown">Maior lucro</em>}
        </span>
        <span className="up-name" style={{ "--rc": o.kind === "unique" ? "#af6025" : "#d4bd8a" } as React.CSSProperties}>
          {o.units > 1 ? `${num(o.units)} × ` : ""}
          {o.name}
        </span>
        {o.baseType && <span className="up-base">{o.baseType}</span>}
      </span>
      <span className="opp-steps">
        <Step
          n={1}
          verb="Compre"
          where={o.kind === "sellHigh" ? "na Casa de Câmbio" : "no trade"}
          unit={o.unitCostEx}
          divineEx={divineEx}
          deal={o.kind === "sellHigh" ? null : o.buy}
          names={names}
        />
        <Step
          n={2}
          verb="Venda"
          where={o.kind === "buyLow" ? "na Casa de Câmbio" : o.kind === "unique" ? "no trade" : "no trade"}
          unit={o.unitSellEx}
          divineEx={divineEx}
          deal={o.sell}
          names={names}
        />
        {o.warnings.length > 0 && (
          <span className="up-warn"><Glyph.Warning />{o.warnings.join(" · ")}</span>
        )}
      </span>
      <span className="opp-profit">
        <span className="opp-gain">+<Money ex={o.profitEx} divineEx={divineEx} big /></span>
        <span className="muted small">
          {num(o.marginPct)}% sobre {fmtEx(o.costEx, divineEx).amount} {CURRENCY_LABELS[fmtEx(o.costEx, divineEx).cur]}
        </span>
        <span className="opp-actions">
          {o.buy?.whisper && o.kind !== "sellHigh" && (
            <button className="btn small" onClick={() => onCopy(o.buy!.whisper!, `${o.key}:buy`)}>
              {copied === `${o.key}:buy` ? "Copiado!" : "Copiar compra"}
            </button>
          )}
          {o.sell?.whisper && (
            <button className="btn small" onClick={() => onCopy(o.sell!.whisper!, `${o.key}:sell`)}>
              {copied === `${o.key}:sell` ? "Copiado!" : "Copiar venda"}
            </button>
          )}
          <button className="link" onClick={() => openUrl(o.tradeUrl)}>
            <Glyph.External /> trade
          </button>
        </span>
      </span>
    </li>
  );
}

function Step({
  n, verb, where, unit, divineEx, deal, names,
}: {
  n: number;
  verb: string;
  where: string;
  unit: number;
  divineEx: number | null;
  deal: Deal | null;
  names: Record<string, string>;
}) {
  const f = fmtEx(unit, divineEx);
  return (
    <span className="step">
      <i>{n}</i>
      <span>
        {verb} {where} a <b>{f.amount} {CURRENCY_LABELS[f.cur]}</b> cada
        {deal && (
          <span className="who">
            {" "}de <b>{deal.seller}</b> <span className={`st ${deal.status}`}>{STATUS_LABEL[deal.status] ?? deal.status}</span>
            {": "}
            {verb === "Compre" ? (
              <>paga <Amount amount={deal.payAmount} currency={deal.payCurrency} names={names} /></>
            ) : (
              <>recebe <Amount amount={deal.getAmount} currency={deal.getCurrency} names={names} /></>
            )}
          </span>
        )}
      </span>
    </span>
  );
}
