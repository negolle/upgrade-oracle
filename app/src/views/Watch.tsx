import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { dismissAlert, useAlerts, useVendorEvent, type Alert, type VendorSearch } from "../lib/watch";
import { SLOT_LABELS, CURRENCY_LABELS } from "../lib/format";
import { Currency } from "./OracleReport";
import { Glyph } from "../ui/icons";

const sg = (v: number, dig = 0, suf = "") => `${v > 0 ? "+" : "−"}${Math.abs(v).toFixed(dig).replace(".", ",")}${suf}`;
const expiresAt = (alert: Alert) => (alert.foundAt + 2 * 60 * 60) * 1000;

/**
 * Cheap upgrades the watch found, as one quiet line that opens into a short list. Nothing
 * shows while there are none.
 */
export function AlertStrip() {
  const s = useAlerts();
  const [open, setOpen] = useState(false);
  const [now, setNow] = useState(Date.now);
  const alerts = s.alerts.filter((alert) => expiresAt(alert) > now);
  const nextExpiry = Math.min(...alerts.map(expiresAt));
  useEffect(() => {
    if (!Number.isFinite(nextExpiry)) return;
    const timer = setTimeout(() => setNow(Date.now()), Math.max(1, nextExpiry - Date.now()));
    return () => clearTimeout(timer);
  }, [nextExpiry, now]);
  if (!alerts.length) return null;
  const top = alerts[0].upgrade;
  return (
    <section className={`alert-strip ${open ? "expanded" : ""}`}>
      <button className="alert-head" onClick={() => setOpen((o) => !o)} title="Upgrades baratos que o Oráculo achou no trade">
        <span className="alert-dot" />
        <span className="alert-sum">
          <b>{SLOT_LABELS[top.slot] ?? top.slot}</b> {gains(top)} por {price(top)}
        </span>
        {alerts.length > 1 && <span className="muted small">+{alerts.length - 1}</span>}
        <span className="spacer" />
        <span className="alert-caret">{open ? "▾" : "▸"}</span>
      </button>
      {open && (
        <ul className="alert-list">
          {alerts.map(({ upgrade: u }) => (
            <li key={u.listingId}>
              <div className="alert-main">
                <span className="alert-slot">{SLOT_LABELS[u.slot] ?? u.slot}</span>
                <span className="alert-name">{u.name}</span>
                <span className="alert-gain">{gains(u)}</span>
                <span className="alert-price">{u.priceAmount.toLocaleString("pt-BR", { maximumFractionDigits: 1 })}<Currency id={u.priceCurrency} title={CURRENCY_LABELS[u.priceCurrency] ?? u.priceCurrency} /></span>
              </div>
              {u.warnings.length > 0 && <p className="hk-warn small"><Glyph.Warning /> {u.warnings.join(" · ")}</p>}
              <div className="row alert-acts">
                <button className="link" onClick={() => openUrl(u.tradeUrl)}><Glyph.External /> trade</button>
                {u.whisper && <button className="link" onClick={() => invoke("copy_text", { text: u.whisper })}>Copiar compra</button>}
                <button className="link" onClick={() => dismissAlert(u.listingId)}>Dispensar</button>
              </div>
            </li>
          ))}
          <li className="muted small alert-status">Vigia: {s.status}</li>
        </ul>
      )}
    </section>
  );
}

function gains(u: { dpsPct: number; ehpPct: number; life: number }) {
  const out: string[] = [];
  if (Math.abs(u.dpsPct) >= 0.5) out.push(`${sg(u.dpsPct, 1, "%")} DPS`);
  if (Math.abs(u.life) >= 10) out.push(`${sg(u.life)} vida`);
  else if (Math.abs(u.ehpPct) >= 0.5) out.push(`${sg(u.ehpPct, 1, "%")} defesa`);
  return out.slice(0, 2).join(", ") || "melhor";
}

function price(u: { priceAmount: number; priceCurrency: string }) {
  return `${u.priceAmount.toLocaleString("pt-BR", { maximumFractionDigits: 1 })} ${CURRENCY_LABELS[u.priceCurrency] ?? u.priceCurrency}`;
}

/** The vendor search of the build, piece by piece, with a copy button (Alt+R does the same in the game). */
export function VendorSearchCard({ hotkey, hasBuild }: { hotkey: string; hasBuild: boolean }) {
  const ev = useVendorEvent();
  const [search, setSearch] = useState<VendorSearch | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!hasBuild) return;
    invoke<VendorSearch>("vendor_search").then((s) => { setSearch(s); setError(null); }).catch((e) => setError(String(e)));
  }, [hasBuild, ev?.at]);

  const keys = hotkey.split("+");
  return (
    <section className="search-box vendor">
      <h3 className="col-title">Busca do vendedor <span className="kbds">{keys.map((k, i) => <span key={k}>{i > 0 && "+"}<kbd>{k}</kbd></span>)}</span></h3>
      {!hasBuild && <p className="muted small">Importe a build: a busca sai do que ela precisa (níveis de habilidade, dano, movimento, resistências que faltam, vida).</p>}
      {error && hasBuild && <p className="error small">{error}</p>}
      {search && (
        <>
          <code>{search.text}</code>
          <div className="vendor-pieces">
            {search.wants.map((w) => (
              <span key={w.piece} className="lst" title={w.stat}><b>{w.piece}</b> <i>{w.label}</i></span>
            ))}
          </div>
          {search.leftOut.length > 0 && (
            <p className="muted small">Ficou de fora (limite de 250 letras ou mod que não existe na liga): {search.leftOut.join(", ")}.</p>
          )}
          <div className="row">
            <button className="btn small" onClick={() => invoke("copy_text", { text: search.text }).then(() => { setCopied(true); setTimeout(() => setCopied(false), 1500); })}>
              <Glyph.Scroll /> {copied ? "Copiado" : "Copiar busca"}
            </button>
            <span className="muted small">
              No jogo, com a janela do vendedor aberta, aperte {keys.map((k, i) => <span key={k}>{i > 0 && "+"}<kbd>{k}</kbd></span>)} e cole com Ctrl+V na busca: os itens que servem para {search.build} acendem.
              {search.lang === "pt-BR" ? " Escrita em português, como o seu jogo." : ""}
            </span>
          </div>
        </>
      )}
    </section>
  );
}

/** Error of the last Alt+R press, shown in the floating panel (success opens nothing). */
export function VendorError() {
  const ev = useVendorEvent();
  if (!ev || ev.kind !== "error" || Date.now() - ev.at > 60_000) return null;
  return <div className="note bad"><Glyph.Warning /> Busca do vendedor: {ev.message}</div>;
}
