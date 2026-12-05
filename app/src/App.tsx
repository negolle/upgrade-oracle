import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AnalysisOptions, BuildSummary, Progress, Upgrade } from "./lib/types";
import { SEARCHABLE, SLOT_LABELS } from "./lib/format";
import { UpdateBanner } from "./UpdateBanner";
import { Tutorial } from "./Tutorial";
import { PaperDoll, FrameCorners, type SlotState } from "./views/PaperDoll";
import { BuildHeader } from "./views/BuildHeader";
import { UpgradeList } from "./views/Upgrades";
import { ItemOracle } from "./views/ItemOracle";
import { useOracle } from "./lib/oracle";
import { Glyph, Sigil } from "./ui/icons";
import { TooltipProvider } from "./ui/Tooltip";
import { RARITY_COLOR } from "./lib/item";
import "./theme.css";

type SlotStatus = { message: string; state: SlotState };
type View = "upgrades" | "oracle";

// Keep the doll's slot order when listing slots elsewhere.
const SLOT_ORDER = SEARCHABLE;

function App() {
  const [view, setView] = useState<View>("upgrades");
  const [code, setCode] = useState("");
  const [build, setBuild] = useState<BuildSummary | null>(null);
  const [importing, setImporting] = useState(false);
  const [importOpen, setImportOpen] = useState(true);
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
  // A new item analysis (hotkey in the game) brings the oracle tab forward.
  const oracle = useOracle();
  useEffect(() => {
    if (oracle.status === "reading") setView("oracle");
  }, [oracle.status]);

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
              Object.entries(s).map(([k, v]) => [k, v.state === "queued" ? { message: "não buscado", state: "idle" } : v]),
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

  // Alt+P with the app focused opens the item oracle view. In the game, the global hotkey
  // copies the item and opens the floating oracle window.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.altKey && e.key.toLowerCase() === "p") {
        e.preventDefault();
        setView("oracle");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  async function importBuild() {
    setImporting(true);
    setError(null);
    try {
      const b = await invoke<BuildSummary>("import_build", { code });
      setBuild(b);
      setTutorialOpen(false);
      setImportOpen(false);
      setSelected(b.items.map((i) => i.slot).filter((s) => SEARCHABLE.includes(s)));
      setUpgrades([]);
      setSlotStatus({});
      setSlotFilter("all");
    } catch (e) {
      setError(String(e));
    } finally {
      setImporting(false);
    }
  }

  async function startAnalysis() {
    setUpgrades([]);
    setSlotFilter("all");
    setSlotStatus(Object.fromEntries(selected.map((s) => [s, { message: "na fila", state: "queued" as const }])));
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

  const ranked = useMemo(() => [...upgrades].sort((a, b) => b.score - a.score || b.gain - a.gain), [upgrades]);
  const shown = useMemo(
    () => ranked.filter((u) => slotFilter === "all" || u.slot === slotFilter),
    [ranked, slotFilter],
  );
  const found = useMemo(() => {
    const m: Record<string, number> = {};
    for (const u of upgrades) m[u.slot] = (m[u.slot] ?? 0) + 1;
    return m;
  }, [upgrades]);
  const resultSlots = SLOT_ORDER.filter((s) => found[s]);

  const searchable = build?.items.map((i) => i.slot).filter((s) => SEARCHABLE.includes(s)) ?? [];
  const tracked = Object.values(slotStatus);
  const finished = tracked.filter((t) => t.state === "done" || t.state === "error").length;
  const current = Object.entries(slotStatus).find(([, v]) => v.state === "running");

  function toggleSlot(slot: string) {
    if (!build || running || !SEARCHABLE.includes(slot)) return;
    setSelected((cur) => (cur.includes(slot) ? cur.filter((x) => x !== slot) : [...cur, slot]));
  }

  return (
    <TooltipProvider>
      <div className="shell">
        <Embers />
        <header className="topbar">
          <div className="brand">
            <Sigil className="brand-sigil" />
            <div>
              <h1>Upgrade Oracle</h1>
              <span className="brand-sub">Path of Exile 2</span>
            </div>
          </div>
          <nav className="tabs">
            <button className={view === "upgrades" ? "on" : ""} onClick={() => setView("upgrades")}>
              Upgrades da build
            </button>
            <button className={view === "oracle" ? "on" : ""} onClick={() => setView("oracle")}>
              Oráculo de itens <kbd>Alt+P</kbd>
            </button>
          </nav>
          <div className={`trade-seal ${loggedIn ? "on" : ""}`}>
            <span className="dot" />
            <span className="ts-text">
              <b>{loggedIn ? "Conectado ao trade" : "Sem login no trade"}</b>
              <span>{loggedIn ? "busca ponderada" : "busca simples"}</span>
            </span>
            {loggedIn ? (
              <button className="btn ghost small" onClick={() => invoke<{ loggedIn: boolean }>("logout").then((a) => setLoggedIn(a.loggedIn))}>
                Sair
              </button>
            ) : (
              <button className="btn ghost small" onClick={() => invoke("open_login").catch((e) => setError(String(e)))}>
                <Glyph.Key /> Entrar
              </button>
            )}
          </div>
        </header>

        <UpdateBanner />

        {view === "oracle" ? (
          <main className="single">
            <ItemOracle hasBuild={!!build} />
          </main>
        ) : (
          <main className="layout">
            <aside className="left">
              <PaperDoll
                items={build?.items ?? []}
                selected={selected}
                status={slotStatus}
                found={found}
                locked={!build || running}
                focus={slotFilter}
                onToggle={toggleSlot}
                onFocus={setSlotFilter}
              />
              {build && (
                <div className="doll-actions">
                  <span className="muted small">
                    <b className="gold">{selected.length}</b> de {searchable.length} espaços na busca
                  </span>
                  <span className="spacer" />
                  <button className="link" disabled={running} onClick={() => setSelected(searchable)}>Todos</button>
                  <button className="link" disabled={running} onClick={() => setSelected([])}>Nenhum</button>
                </div>
              )}
              {!build && <p className="doll-hint muted small">Importe uma build para ver o seu equipamento aqui.</p>}
              {build && <Legend />}
            </aside>

            <div className="right">
              {(!build || importOpen) && (
                <section className={`import frame ${build ? "compact" : ""}`}>
                  <FrameCorners />
                  {!build && (
                    <div className="import-hero">
                      <h2>Descubra o próximo upgrade da sua build</h2>
                      <p className="muted">
                        Cole o código do Path of Building. O Oráculo lê o seu equipamento, busca no trade e simula cada
                        item na sua build para mostrar o que vale cada exalt.
                      </p>
                    </div>
                  )}
                  <label htmlFor="code" className="field-label">Código da build do Path of Building</label>
                  <div className="inscription">
                    <textarea
                      id="code"
                      value={code}
                      onChange={(e) => setCode(e.target.value)}
                      placeholder="Cole aqui o código exportado pelo Path of Building (PoE2)"
                      rows={build ? 2 : 4}
                      spellCheck={false}
                    />
                  </div>
                  <div className="row">
                    <button className="btn primary" onClick={importBuild} disabled={!code.trim() || importing}>
                      <Glyph.Rune /> {importing ? "Lendo build…" : "Importar build"}
                    </button>
                    {build && (
                      <button className="btn ghost" onClick={() => setImportOpen(false)}>Cancelar</button>
                    )}
                    {error && <span className="error">{error}</span>}
                  </div>
                  <Tutorial open={tutorialOpen} onToggle={() => setTutorialOpen((o) => !o)} />
                </section>
              )}

              {build && <BuildHeader build={build} onChangeBuild={() => setImportOpen((o) => !o)} />}

              {build && (
                <section className="ritual frame">
                  <div className="ritual-row">
                    <label className="field">
                      <span className="field-label">Liga</span>
                      <select value={league} onChange={(e) => setLeague(e.target.value)} disabled={running}>
                        {leagues.map((l) => (
                          <option key={l}>{l}</option>
                        ))}
                      </select>
                    </label>
                    <Weight label="Peso do dano" icon={<Glyph.Dps />} value={dpsWeight} onChange={setDpsWeight} cls="dps" />
                    <Weight label="Peso da defesa" icon={<Glyph.Ehp />} value={ehpWeight} onChange={setEhpWeight} cls="def" />
                  </div>
                  <div className="ritual-go">
                    {tracked.length > 0 ? (
                      <div className={`progress ${running ? "live" : ""}`}>
                        <div className="pbar"><i style={{ width: `${(finished / tracked.length) * 100}%` }} /></div>
                        <span className="ptext">
                          {waiting ? (
                            <><Glyph.Hourglass className="spin-slow" /> Aguardando {waiting}s pelo limite do trade…</>
                          ) : running && current ? (
                            <><span className="pulse-dot" /> {SLOT_LABELS[current[0]] ?? current[0]}: {current[1].message}</>
                          ) : running ? (
                            <><span className="pulse-dot" /> Preparando a busca…</>
                          ) : (
                            <>Busca concluída: {upgrades.length} upgrade{upgrades.length === 1 ? "" : "s"} em {finished} espaço{finished === 1 ? "" : "s"}</>
                          )}
                        </span>
                        <span className="pcount">{finished}/{tracked.length}</span>
                      </div>
                    ) : (
                      <span className="muted small go-hint">
                        O Oráculo busca no trade os espaços marcados no equipamento e simula cada anúncio na sua build.
                      </span>
                    )}
                    {running ? (
                      <button className="btn danger big" onClick={() => invoke("cancel_analysis")}>
                        Parar busca
                      </button>
                    ) : (
                      <button className="btn primary big" onClick={startAnalysis} disabled={!selected.length || !league}>
                        <Glyph.Eye /> Buscar upgrades
                      </button>
                    )}
                  </div>
                  {error && build && <span className="error">{error}</span>}
                </section>
              )}

              {upgrades.length > 0 && (
                <UpgradeList
                  upgrades={shown}
                  best={ranked[0]?.score ?? 0}
                  filter={slotFilter}
                  setFilter={setSlotFilter}
                  slots={resultSlots}
                />
              )}

              {build && upgrades.length === 0 && running && (
                <section className="scrying frame">
                  <div className="scry-orb" />
                  <span className="muted">O Oráculo está consultando o trade. Os resultados aparecem aqui conforme chegam.</span>
                </section>
              )}

              <footer className="muted small">
                This product isn't affiliated with or endorsed by Grinding Gear Games in any way.
              </footer>
            </div>
          </main>
        )}
      </div>
    </TooltipProvider>
  );
}

function Weight({
  label, icon, value, onChange, cls,
}: { label: string; icon: React.ReactNode; value: number; onChange: (v: number) => void; cls: string }) {
  return (
    <label className={`field weight ${cls}`}>
      <span className="field-label">{icon}{label}<b>{value.toFixed(1)}</b></span>
      <input
        type="range"
        min="0"
        max="2"
        step="0.1"
        value={value}
        onChange={(e) => onChange(+e.target.value)}
        style={{ "--p": `${(value / 2) * 100}%` } as React.CSSProperties}
      />
    </label>
  );
}

function Legend() {
  return (
    <section className="legend frame">
      <h4>Como ler</h4>
      <div className="legend-rarity">
        {(["normal", "magic", "rare", "unique"] as const).map((r) => (
          <span key={r}><i style={{ "--c": RARITY_COLOR[r] } as React.CSSProperties} />{RARITY_NAME[r]}</span>
        ))}
      </div>
      <div className="legend-row"><span className="seal lit" /> Espaço incluído na busca. Clique no item para tirar ou incluir.</div>
      <div className="legend-row"><span className="found-badge">3</span> Upgrades encontrados. Clique no número para filtrar a lista.</div>
    </section>
  );
}

const RARITY_NAME = { normal: "Normal", magic: "Mágico", rare: "Raro", unique: "Único" };

/** Slow embers drifting up behind everything. Purely decorative. */
function Embers() {
  const embers = useMemo(
    () =>
      Array.from({ length: 22 }, (_, i) => ({
        left: (i * 37 + 11) % 100,
        delay: -((i * 1.7) % 14),
        dur: 11 + ((i * 5) % 9),
        size: 2 + (i % 3),
        drift: ((i % 5) - 2) * 18,
      })),
    [],
  );
  return (
    <div className="embers" aria-hidden="true">
      {embers.map((e, i) => (
        <i
          key={i}
          style={{
            left: `${e.left}%`,
            animationDelay: `${e.delay}s`,
            animationDuration: `${e.dur}s`,
            width: e.size,
            height: e.size,
            "--drift": `${e.drift}px`,
          } as React.CSSProperties}
        />
      ))}
    </div>
  );
}

export default App;
