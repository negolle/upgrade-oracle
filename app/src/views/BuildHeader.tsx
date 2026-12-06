import type { BuildAssumptions, BuildSummary } from "../lib/types";
import { Glyph } from "../ui/icons";

const fmt = (v?: number) => (v == null ? "—" : Math.round(v).toLocaleString("pt-BR"));
const RES_CAP = 75;

const ENEMY: Record<string, string> = {
  None: "monstro comum",
  Boss: "chefe",
  Pinnacle: "chefe pináculo",
  Uber: "chefe pináculo uber",
};

/** "Ato 1: penalidade de resistência 0%, contra monstro comum nível 4". */
export function describeAssumptions(a: BuildAssumptions): string {
  const where = a.act === "endgame" ? "Fim de jogo" : a.act ? `Ato ${a.act}` : "Build";
  const enemy = `${ENEMY[a.enemy] ?? a.enemy}${a.enemyLevel ? ` nível ${a.enemyLevel}` : ""}`;
  return `${where}: penalidade de resistência ${a.resistancePenalty}%, contra ${enemy}`;
}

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

      <details className="upgrade-detail build-details">
        <summary>Atributos da build</summary>
        <dl className="figures">
          <Figure label="Vida" value={fmt(s.Life)} cls="life" />
          <Figure label="Escudo de energia" value={fmt(s.EnergyShield)} cls="es" />
          <Figure label="DPS" value={fmt(dps)} cls="dps" />
          <Figure label="Vida efetiva" value={fmt(s.TotalEHP)} cls="ehp" />
        </dl>

        <div className="resists">
          <Resist el="fire" label="Fogo" value={s.FireResist} missing={s.MissingFireResist} />
          <Resist el="cold" label="Frio" value={s.ColdResist} missing={s.MissingColdResist} />
          <Resist el="lightning" label="Raio" value={s.LightningResist} missing={s.MissingLightningResist} />
          <Resist el="chaos" label="Caos" value={s.ChaosResist} missing={s.MissingChaosResist} />
        </div>
        {build.assumptions && (
          <p
            className="muted small sheet-note"
            title={
              build.assumptions.adjusted.length
                ? "A build não mudou isso na aba Configuration do Path of Building, que usa valores de fim de jogo por padrão (-60% e chefe pináculo nível 82). O app usou o ponto da campanha pelo nível do personagem. Para outro cenário, mude na aba Configuration do PoB e salve."
                : "Valores da aba Configuration do Path of Building."
            }
          >
            {describeAssumptions(build.assumptions)}
            {build.assumptions.adjusted.length ? " (pelo nível do personagem)" : ""}
          </p>
        )}
      </details>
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

function Resist({ el, label, value, missing }: { el: "fire" | "cold" | "lightning" | "chaos"; label: string; value?: number; missing?: number }) {
  const v = value ?? 0;
  // The build's own cap (75% unless something raises it): what it has plus what it misses.
  const cap = missing != null ? v + missing : RES_CAP;
  const pct = Math.max(0, Math.min(1, v / cap));
  const state = v >= cap ? "capped" : v < 0 ? "neg" : "";
  return (
    <div className={`resist ${el} ${state}`} title={`${label}: ${v}% (teto ${cap}%)`}>
      <div className="rt">
        <span>{label}</span>
        <b>{Math.round(v)}%</b>
      </div>
      <div className="bar"><i style={{ width: `${pct * 100}%` }} /></div>
    </div>
  );
}
