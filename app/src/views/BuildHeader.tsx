import type { BuildSummary } from "../lib/types";
import { Glyph } from "../ui/icons";

const fmt = (v?: number) => (v == null ? "—" : Math.round(v).toLocaleString("pt-BR"));
const RES_CAP = 75;

/** Character sheet: identity, the four numbers that matter and resistances against the cap. */
export function BuildHeader({ build, onChangeBuild }: { build: BuildSummary; onChangeBuild: () => void }) {
  const s = build.stats;
  const cls = [build.ascendancy, build.className].find((c) => c && c !== "None") ?? "Build";
  const base = build.ascendancy && build.className && build.ascendancy !== build.className ? build.className : null;
  const dps = s.FullDPS || s.CombinedDPS;
  return (
    <section className="sheet panel">
      <header className="sheet-head">
        <div className="sheet-id">
          <h2>{cls}</h2>
          <div className="sheet-sub">
            <span>Nível {build.level ?? "?"}</span>
            {base && <span>{base}</span>}
            {build.mainSkill && <span className="skill">{build.mainSkill}</span>}
            {build.source?.name && <span className="muted" title={build.source.path}>“{build.source.name}” do Path of Building</span>}
            <span className="muted">PoB {build.pobVersion}</span>
          </div>
        </div>
        <button className="btn quiet small" onClick={onChangeBuild}>
          <Glyph.Scroll /> Trocar build
        </button>
      </header>

      <dl className="figures">
        <Figure label="Vida" value={fmt(s.Life)} cls="life" />
        <Figure label="Escudo de energia" value={fmt(s.EnergyShield)} cls="es" />
        <Figure label="DPS" value={fmt(dps)} cls="dps" />
        <Figure label="Vida efetiva" value={fmt(s.TotalEHP)} cls="ehp" />
      </dl>

      <div className="resists">
        <Resist el="fire" label="Fogo" value={s.FireResist} />
        <Resist el="cold" label="Frio" value={s.ColdResist} />
        <Resist el="lightning" label="Raio" value={s.LightningResist} />
        <Resist el="chaos" label="Caos" value={s.ChaosResist} />
      </div>
    </section>
  );
}

function Figure({ label, value, cls }: { label: string; value: string; cls: string }) {
  return (
    <div className={`figure ${cls}`}>
      <dt>{label}</dt>
      <dd>{value}</dd>
    </div>
  );
}

function Resist({ el, label, value }: { el: "fire" | "cold" | "lightning" | "chaos"; label: string; value?: number }) {
  const v = value ?? 0;
  const pct = Math.max(0, Math.min(1, v / RES_CAP));
  const state = v >= RES_CAP ? "capped" : v < 0 ? "neg" : "";
  return (
    <div className={`resist ${el} ${state}`} title={`${label}: ${v}% (teto ${RES_CAP}%)`}>
      <div className="rt">
        <span>{label}</span>
        <b>{Math.round(v)}%</b>
      </div>
      <div className="bar"><i style={{ width: `${pct * 100}%` }} /></div>
    </div>
  );
}
