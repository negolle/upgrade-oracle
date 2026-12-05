import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import type { AnalysisOptions, BuildSummary, Progress, Upgrade } from "./lib/types";
import { SEARCHABLE, SLOT_LABELS, describeGains, formatPrice } from "./lib/format";
import { UpdateBanner } from "./UpdateBanner";
import { Tutorial } from "./Tutorial";
import "./App.css";

type SlotStatus = { message: string; state: "idle" | "running" | "done" | "error" };

function App() {
  const [code, setCode] = useState("");
  const [build, setBuild] = useState<BuildSummary | null>(null);
  const [importing, setImporting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [leagues, setLeagues] = useState<string[]>([]);
  const [league, setLeague] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const [dpsWeight, setDpsWeight] = useState(1);
  const [ehpWeight, setEhpWeight] = useState(0.5);
  const [rates, setRates] = useState<Record<string, number>>({});

  const [running, setRunning] = useState(false);
  const [waiting, setWaiting] = useState<number | null>(null);
  const [slotStatus, setSlotStatus] = useState<Record<string, SlotStatus>>({});
  const [upgrades, setUpgrades] = useState<Upgrade[]>([]);
  const [slotFilter, setSlotFilter] = useState<string>("all");
  const [loggedIn, setLoggedIn] = useState(false);
  // Open until the first build is imported; the user can toggle it any time.
  const [tutorialOpen, setTutorialOpen] = useState(true);

  useEffect(() => {
    invoke<{ loggedIn: boolean }>("auth_status").then((a) => setLoggedIn(a.loggedIn)).catch(() => {});
    const un = listen<{ loggedIn: boolean }>("auth", ({ payload }) => setLoggedIn(payload.loggedIn));
    return () => {
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    invoke<Record<string, number>>("default_rates").then(setRates);
    invoke<string[]>("list_leagues")
      .then((ls) => {
        setLeagues(ls);
        setLeague((cur) => cur || ls[0] || "Standard");
      })
      .catch(() => {
        setLeagues(["Standard"]);
        setLeague("Standard");
      });
  }, []);

  useEffect(() => {
    const unlisten = listen<Progress>("analysis", ({ payload: p }) => {
      switch (p.kind) {
        case "slot":
          setWaiting(null);
          setSlotStatus((s) => ({ ...s, [p.slot]: { message: p.message, state: "running" } }));
          break;
        case "waiting":
          setWaiting(p.seconds);
          break;
        case "result":
          setUpgrades((u) => [...u, p.upgrade]);
          break;
        case "slotDone":
          setSlotStatus((s) => ({
            ...s,
            [p.slot]: { message: `${p.found} upgrades em ${p.checked} anúncios`, state: "done" },
          }));
          break;
        case "slotError":
          setSlotStatus((s) => ({ ...s, [p.slot]: { message: p.message, state: "error" } }));
          break;
        case "done":
          // Slots still queued when the run stopped early (cancel, network, rate limit).
          setSlotStatus((s) =>
            Object.fromEntries(
              Object.entries(s).map(([k, v]) => [k, v.state === "idle" ? { message: "não buscado", state: "idle" } : v]),
            ),
          );
          setRunning(false);
          setWaiting(null);
          break;
      }
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  // Count down the rate-limit wait shown to the user.
  useEffect(() => {
    if (!waiting) return;
    const t = setTimeout(() => setWaiting((w) => (w && w > 1 ? w - 1 : null)), 1000);
    return () => clearTimeout(t);
  }, [waiting]);

  async function importBuild() {
    setImporting(true);
    setError(null);
    try {
      const b = await invoke<BuildSummary>("import_build", { code });
      setBuild(b);
      setTutorialOpen(false);
      setSelected(b.items.map((i) => i.slot).filter((s) => SEARCHABLE.includes(s)));
      setUpgrades([]);
      setSlotStatus({});
    } catch (e) {
      setError(String(e));
    } finally {
      setImporting(false);
    }
  }

  async function startAnalysis() {
    setUpgrades([]);
    setSlotStatus(Object.fromEntries(selected.map((s) => [s, { message: "na fila", state: "idle" }])));
    setError(null);
    const options: AnalysisOptions = { league, slots: selected, dpsWeight, ehpWeight, listingsPerSlot: 20, rates };
    try {
      setRunning(true);
      await invoke("start_analysis", { options });
    } catch (e) {
      setRunning(false);
      setError(String(e));
    }
  }

  const sorted = useMemo(
    () =>
      upgrades
        .filter((u) => slotFilter === "all" || u.slot === slotFilter)
        .sort((a, b) => b.score - a.score || b.gain - a.gain),
    [upgrades, slotFilter],
  );

  const s = build?.stats;

  return (
    <main className="app">
      <UpdateBanner />
      <header>
        <h1>Upgrade Oracle</h1>
        <span className="muted">Path of Exile 2</span>
        <span className="spacer" />
        {loggedIn ? (
          <>
            <span className="ok small">Conectado ao trade: busca ponderada</span>
            <button className="secondary" onClick={() => invoke<{ loggedIn: boolean }>("logout").then((a) => setLoggedIn(a.loggedIn))}>
              Sair
            </button>
          </>
        ) : (
          <>
            <span className="muted small">Sem login: busca simples</span>
            <button className="secondary" onClick={() => invoke("open_login").catch((e) => setError(String(e)))}>
              Entrar no Path of Exile
            </button>
          </>
        )}
      </header>

      <section className="card">
        <label htmlFor="code">Código da build do Path of Building</label>
        <textarea
          id="code"
          value={code}
          onChange={(e) => setCode(e.target.value)}
          placeholder="Cole aqui o código exportado pelo Path of Building (PoE2)"
          rows={3}
        />
        <div className="row">
          <button onClick={importBuild} disabled={!code.trim() || importing}>
            {importing ? "Lendo build…" : "Importar build"}
          </button>
          {error && <span className="error">{error}</span>}
        </div>
        <Tutorial open={tutorialOpen} onToggle={() => setTutorialOpen((o) => !o)} />
      </section>

      {build && s && (
        <section className="card">
          <div className="build-head">
            <strong>
              {[build.ascendancy, build.className].find((c) => c && c !== "None") ?? "Build"}
              {build.level ? ` nível ${build.level}` : ""}
            </strong>
            <span>{build.mainSkill}</span>
            <span className="muted">PoB {build.pobVersion}</span>
          </div>
          <div className="stats">
            <Stat label="DPS" value={s.FullDPS || s.CombinedDPS} />
            <Stat label="Vida" value={s.Life} />
            <Stat label="ES" value={s.EnergyShield} />
            <Stat label="EHP" value={s.TotalEHP} />
            <Stat label="Fogo" value={s.FireResist} suffix="%" />
            <Stat label="Frio" value={s.ColdResist} suffix="%" />
            <Stat label="Raio" value={s.LightningResist} suffix="%" />
            <Stat label="Caos" value={s.ChaosResist} suffix="%" />
          </div>

          <div className="slots">
            {build.items
              .filter((i) => SEARCHABLE.includes(i.slot))
              .map((i) => {
                const st = slotStatus[i.slot];
                return (
                  <label key={i.slot} className={`slot ${st?.state ?? ""}`}>
                    <input
                      type="checkbox"
                      checked={selected.includes(i.slot)}
                      disabled={running}
                      onChange={(e) =>
                        setSelected((cur) =>
                          e.target.checked ? [...cur, i.slot] : cur.filter((x) => x !== i.slot),
                        )
                      }
                    />
                    <span className="slot-name">{SLOT_LABELS[i.slot] ?? i.slot}</span>
                    <span className="slot-body">
                      <span className="muted ellipsis">{i.name}</span>
                      {st && (
                        <span className={`slot-status ${st.state} ellipsis`} title={st.message}>
                          {st.message}
                        </span>
                      )}
                    </span>
                  </label>
                );
              })}
          </div>

          <div className="row controls">
            <label>
              Liga
              <select value={league} onChange={(e) => setLeague(e.target.value)} disabled={running}>
                {leagues.map((l) => (
                  <option key={l}>{l}</option>
                ))}
              </select>
            </label>
            <label>
              Peso DPS
              <input type="number" step="0.1" min="0" value={dpsWeight} onChange={(e) => setDpsWeight(+e.target.value)} />
            </label>
            <label>
              Peso defesa (EHP)
              <input type="number" step="0.1" min="0" value={ehpWeight} onChange={(e) => setEhpWeight(+e.target.value)} />
            </label>
            {running ? (
              <button className="secondary" onClick={() => invoke("cancel_analysis")}>
                Parar
              </button>
            ) : (
              <button onClick={startAnalysis} disabled={!selected.length || !league}>
                Buscar upgrades
              </button>
            )}
            {waiting && <span className="muted">Aguardando {waiting}s pelo limite do trade…</span>}
          </div>
        </section>
      )}

      {upgrades.length > 0 && (
        <section className="card">
          <div className="row">
            <h2>Melhores upgrades por custo-benefício</h2>
            <select value={slotFilter} onChange={(e) => setSlotFilter(e.target.value)}>
              <option value="all">Todos os slots</option>
              {[...new Set(upgrades.map((u) => u.slot))].map((sl) => (
                <option key={sl} value={sl}>
                  {SLOT_LABELS[sl] ?? sl}
                </option>
              ))}
            </select>
          </div>
          <ol className="results">
            {sorted.map((u, i) => (
              <li key={i} onClick={() => openUrl(u.tradeUrl)} title={u.itemText}>
                <span className="slot-tag">{SLOT_LABELS[u.slot] ?? u.slot}</span>
                <span className="item-name">{u.name}</span>
                <span className="gains">{describeGains(u).join(", ")}</span>
                <span className="price">{formatPrice(u)}</span>
                {u.warnings.length > 0 && <span className="warn">⚠ {u.warnings.join("; ")}</span>}
              </li>
            ))}
          </ol>
          <p className="muted small">
            Clique num item para abrir a busca no trade. Preços convertidos para exalt com cotação aproximada.
          </p>
        </section>
      )}

      <footer className="muted small">
        This product isn't affiliated with or endorsed by Grinding Gear Games in any way.
      </footer>
    </main>
  );
}

function Stat({ label, value, suffix = "" }: { label: string; value?: number; suffix?: string }) {
  if (value == null) return null;
  return (
    <div className="stat">
      <span className="muted">{label}</span>
      <strong>
        {Math.round(value).toLocaleString("pt-BR")}
        {suffix}
      </strong>
    </div>
  );
}

export default App;
