import type { BuildSummary } from "../lib/types";
import { Glyph } from "../ui/icons";

const fmt = (v?: number) => (v == null ? "—" : Math.round(v).toLocaleString("pt-BR"));
const RES_CAP = 75;

/** Character banner with life and energy shield orbs, damage medallion and resistance gems. */
export function BuildHeader({ build, onChangeBuild }: { build: BuildSummary; onChangeBuild: () => void }) {
  const s = build.stats;
  const cls = [build.ascendancy, build.className].find((c) => c && c !== "None") ?? "Build";
  const base = build.ascendancy && build.className && build.ascendancy !== build.className ? build.className : null;
  const dps = s.FullDPS || s.CombinedDPS;
  return (
    <section className="hero frame">
      <div className="hero-top">
        <div className="level-badge" title="Nível do personagem">
          <span>{build.level ?? "?"}</span>
        </div>
        <div className="hero-id">
          <h2>{cls}</h2>
          <div className="hero-sub">
            {base && <span>{base}</span>}
            {build.mainSkill && (
              <span className="skill"><Glyph.Rune className="gem" /> {build.mainSkill}</span>
            )}
            <span className="muted">PoB {build.pobVersion}</span>
          </div>
        </div>
        <button className="btn ghost small" onClick={onChangeBuild}>
          <Glyph.Scroll /> Trocar build
        </button>
      </div>

      <div className="vitals">
        <Orb kind="life" label="Vida" value={s.Life} />
        <div className="medallions">
          <div className="medal dps">
            <Glyph.Dps />
            <span className="mv">{fmt(dps)}</span>
            <span className="ml">DPS</span>
          </div>
          <div className="medal ehp">
            <Glyph.Ehp />
            <span className="mv">{fmt(s.TotalEHP)}</span>
            <span className="ml">Vida efetiva (EHP)</span>
          </div>
        </div>
        <Orb kind="es" label="Escudo de energia" value={s.EnergyShield} />
      </div>

      <div className="resists">
        <Resist el="fire" label="Fogo" value={s.FireResist} />
        <Resist el="cold" label="Frio" value={s.ColdResist} />
        <Resist el="lightning" label="Raio" value={s.LightningResist} />
        <Resist el="chaos" label="Caos" value={s.ChaosResist} />
      </div>
    </section>
  );
}

function Orb({ kind, label, value }: { kind: "life" | "es"; label: string; value?: number }) {
  const empty = !value;
  return (
    <div className={`orb ${kind} ${empty ? "dry" : ""}`} title={label}>
      <div className="orb-glass">
        <div className="liquid"><i /><i /></div>
        <div className="shine" />
        <span className="ov">{fmt(value)}</span>
      </div>
      <span className="ol">{label}</span>
    </div>
  );
}

function Resist({ el, label, value }: { el: "fire" | "cold" | "lightning" | "chaos"; label: string; value?: number }) {
  const v = value ?? 0;
  const pct = Math.max(0, Math.min(1, v / RES_CAP));
  const Icon = { fire: Glyph.Fire, cold: Glyph.Cold, lightning: Glyph.Lightning, chaos: Glyph.Chaos }[el];
  const state = v >= RES_CAP ? "capped" : v < 0 ? "neg" : "";
  return (
    <div className={`resist ${el} ${state}`} title={`${label}: ${v}% (teto ${RES_CAP}%)`}>
      <span className="gem"><Icon /></span>
      <div className="rb">
        <div className="rt">
          <span>{label}</span>
          <b>{Math.round(v)}%</b>
        </div>
        <div className="bar"><i style={{ width: `${pct * 100}%` }} /></div>
      </div>
    </div>
  );
}
