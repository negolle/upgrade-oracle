import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { WaystoneCheck, WaystoneLevel } from "../lib/oracle";
import { clearTriage, entryOf, loadTriage, rememberWaystone, type TriageEntry } from "../lib/waystones";
import { Glyph } from "../ui/icons";

const TAG: Record<WaystoneLevel, string> = {
  grave: "não aguenta",
  perigo: "perigoso",
  atencao: "atenção",
  leve: "leve",
  neutro: "",
  bom: "bom",
};

/**
 * A waystone read with Alt+D: whether the imported build can run it, each mod marked by how
 * much it hurts this build, and a search that finds the waystones without the bad ones.
 */
export function WaystonePanel({ check, compact }: { check: WaystoneCheck; compact?: boolean }) {
  const bad = check.mods.filter((m) => m.level === "grave" || m.level === "perigo").length;
  return (
    <div className={`item-panel waystone ${compact ? "compact" : ""}`}>
      <section className={`ws-verdict v-${check.verdict}`}>
        <div>
          <span className="sum-k">Waystone{check.tier != null ? ` · grau ${check.tier}` : ""}{check.corrupted ? " · corrompida" : ""}</span>
          <h3>{check.verdictTitle}</h3>
          <p>{check.verdictDetail}</p>
        </div>
        <span className="ws-count" title="Mods graves ou perigosos para a build"><i>{bad}</i></span>
      </section>

      {check.properties.length > 0 && (
        <div className="ws-props">
          {check.properties.map((p) => <span key={p} className="lst">{p}</span>)}
        </div>
      )}

      <section className="ws-mods">
        <h3 className="col-title">Mods {check.build ? <>para <b>{check.build}</b></> : "(sem build importada)"}</h3>
        {check.mods.map((m, i) => (
          <article key={i} className={`ws-mod l-${m.level}`}>
            <div className="ws-line">
              <span className="ws-text">{m.text}</span>
              {TAG[m.level] && <span className="ws-tag">{TAG[m.level]}</span>}
            </div>
            {m.reason && m.level !== "bom" && <p>{m.reason}</p>}
          </article>
        ))}
        {!check.mods.length && (
        <p className="muted small">{check.unidentified ? "Mods escondidos: identifique a waystone e copie de novo." : "Nenhum mod: waystone normal."}</p>
      )}
      </section>

      {check.avoidSearch && <AvoidSearch text={check.avoidSearch} leftOut={check.avoidLeftOut ?? []} />}
      <Triage check={check} />
    </div>
  );
}

const VERDICT_TAG: Record<WaystoneCheck["verdict"], string> = { ok: "rodar", cuidado: "cuidado", nao: "vender" };

/** Every waystone read lately, safest first: Alt+D down a stack, then pick from this list. */
function Triage({ check }: { check: WaystoneCheck }) {
  const [list, setList] = useState<TriageEntry[]>(() => loadTriage());
  useEffect(() => setList(rememberWaystone(check)), [check]);
  if (list.length < 2) return null;
  const current = entryOf(check, 0).key;
  return (
    <section className="ws-triage">
      <h3 className="col-title">
        Waystones lidas nas últimas horas ({list.length})
        <button className="btn small ghost" onClick={() => { clearTriage(); setList([]); }}>Limpar</button>
      </h3>
      <ol>
        {list.map((e) => (
          <li key={e.key} className={`v-${e.verdict} ${e.key === current ? "on" : ""}`}>
            <span className="ws-tag">{VERDICT_TAG[e.verdict]}</span>
            <span>{e.name}{e.tier != null ? ` · grau ${e.tier}` : ""}{e.corrupted ? " · corrompida" : ""}</span>
            <span className="muted small">
              {e.bad > 0 ? `${e.bad} perigoso${e.bad > 1 ? "s" : ""}` : "nada perigoso"}
              {e.good > 0 ? ` · ${e.good} bom${e.good > 1 ? "s" : ""}` : ""}
            </span>
          </li>
        ))}
      </ol>
    </section>
  );
}

function AvoidSearch({ text, leftOut }: { text: string; leftOut: string[] }) {
  const [copied, setCopied] = useState(false);
  return (
    <section className="search-box">
      <h3 className="col-title">Achar waystones seguras</h3>
      <code>{text}</code>
      <div className="row">
        <button
          className="btn small"
          onClick={() => invoke("copy_text", { text }).then(() => { setCopied(true); setTimeout(() => setCopied(false), 1500); })}
        >
          <Glyph.Scroll /> {copied ? "Copiado" : "Copiar busca"}
        </button>
        <span className="muted small">
          Cole na busca do baú ou do dispositivo de mapas: acende as waystones sem nenhum mod grave ou perigoso para a sua build.
        </span>
      </div>
      {leftOut.length > 0 && (
        <p className="small warn">
          Não couberam na busca (limite de 250 letras do jogo), então uma waystone com eles ainda acende: confira à mão {leftOut.join("; ")}.
        </p>
      )}
    </section>
  );
}
