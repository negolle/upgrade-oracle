import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AnalysisOptions, BuildSummary, PobBuild, Progress, Upgrade } from "./lib/types";
import { SEARCHABLE, SLOT_LABELS, fmtDiv, fmtNum } from "./lib/format";
import { UpdateBanner } from "./UpdateBanner";
import { ImportPanel } from "./views/ImportPanel";
import { PaperDoll, type SlotState } from "./views/PaperDoll";
import { BuildHeader } from "./views/BuildHeader";
import { UpgradeList, UpgradeNotice } from "./views/Upgrades";
import { ItemOracle } from "./views/ItemOracle";
import { Opportunities } from "./views/Opportunities";
import { useOracle } from "./lib/oracle";
import { Glyph, Sigil } from "./ui/icons";
import { TooltipProvider } from "./ui/Tooltip";
import { RARITY_COLOR } from "./lib/item";
import { ArtProvider } from "./lib/art";
import { ago, SOURCE_LABEL } from "./lib/price";
import { bestPlan, rankUpgrades, type Ranked, type RankOptions, type SortMode } from "./lib/rank";
import { listingKey, togglePin } from "./lib/compare";
import { NumField } from "./views/Opportunities";
import { searchPriceLimit, walletEx, walletSearchLimit, type Wallet } from "./lib/wallet";
import { addPoints, historyKey, loadHistory, recommendedSlot, saveHistory, searchPriorityKey, snapshot, trends, withSearchPriority, type PricePoint } from "./lib/history";
import { waitMessage, WAIT_HINT } from "./lib/wait";
import { chooseFocusedSlots, FOCUS_COUNT_KEY, focusCount, loadSearchPreferences, SEARCH_MODE_KEY, type SearchMode, type SlotStrength } from "./lib/focusSearch";
import "./theme.css";

/** `checked`: listings simulated in a finished slot (its outcome line counts upgrades live). */
type SlotStatus = { message: string; state: SlotState; checked?: number; cached?: boolean };
type RatesInfo = { league: string; rates: Record<string, number>; source: string; updatedAt: number | null; divineInExalted: number; error: string | null };
type View = "upgrades" | "oracle" | "flip";

// Keep the doll's slot order when listing slots elsewhere.
const SLOT_ORDER = SEARCHABLE;
const NO_RATES: Record<string, number> = {};
const NO_HISTORY: PricePoint[] = [];

function App() {
  const [view, setView] = useState<View>("upgrades");
  const [flipVisited, setFlipVisited] = useState(false);
  const [build, setBuild] = useState<BuildSummary | null>(null);
  // What is being imported: "code" or the path of a PoB build file.
  const [importing, setImporting] = useState<string | null>(null);
  // The PoB build file was saved again after it was imported.
  const [savedAgain, setSavedAgain] = useState(false);
  const [importOpen, setImportOpen] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const [leagues, setLeagues] = useState<string[]>([]);
  const [league, setLeague] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const [preferred, setPreferred] = useState<string[]>([]);
  const [searchPreferences, setSearchPreferences] = useState(() => loadSearchPreferences(localStorage));
  const { mode: searchMode, count: focusedCount } = searchPreferences;
  const [strengthPreview, setStrengthPreview] = useState<{
    build: BuildSummary; dps: number; ehp: number; strengths: Record<string, SlotStrength>; failed: boolean;
  } | null>(null);
  const [dpsWeight, setDpsWeight] = useState(1);
  const [ehpWeight, setEhpWeight] = useState(0.5);
  // Budget in divines (per item and for the whole purchase) and the smallest gain worth
  // listing; both kept between runs.
  const [budgetDiv, setBudgetDiv] = useStored("uo.budgetDiv", 10);
  const [listingsPerSlot, setListingsPerSlot] = useStored("uo.listingsPerSlot", 40);
  const [minGain, setMinGain] = useStored("uo.minGain", 3);
  // Defence targets (0 = none): items that would take the build below one leave the list.
  const [lifeGoal, setLifeGoal] = useStored("uo.goal.life", 0);
  const [esGoal, setEsGoal] = useStored("uo.goal.es", 0);
  const [chaosGoal, setChaosGoal] = useStored("uo.goal.chaos", 0);
  // What the player has to spend (0 everywhere = use the budget).
  const [walletDivines, setWalletDivines] = useStored("uo.wallet.divine", 0);
  const [walletExalts, setWalletExalts] = useStored("uo.wallet.exalted", 0);
  const [walletChaos, setWalletChaos] = useStored("uo.wallet.chaos", 0);
  const [sortMode, setSortMode] = useState<SortMode>("value");
  const [ratesInfo, setRatesInfo] = useState<RatesInfo | null>(null);
  const rates = ratesInfo?.league === league ? ratesInfo.rates : NO_RATES;
  const divineEx = rates.divine || 383;
  const [hotkey, setHotkey] = useState("Alt+D");

  const [running, setRunning] = useState(false);
  const [completedSearches, setCompletedSearches] = useState(0);
  const [waiting, setWaiting] = useState<number | null>(null);
  const [slotStatus, setSlotStatus] = useState<Record<string, SlotStatus>>({});
  const [upgrades, setUpgrades] = useState<Upgrade[]>([]);
  const [pins, setPins] = useState<{ key: string; upgrade: Ranked; preset: PresetId }[]>([]);
  const [slotFilter, setSlotFilter] = useState<string>("all");
  const [loggedIn, setLoggedIn] = useState(false);
  // O trade ignorou o cookie da sessão nesta análise: a busca ponderada não está valendo.
  const [sessionLost, setSessionLost] = useState(false);
  const authRevision = useRef(0);
  // Open until the first build is imported; the user can toggle it any time.
  const [tutorialOpen, setTutorialOpen] = useState(true);

  const currentPreview = strengthPreview && strengthPreview.build === build &&
    strengthPreview.dps === dpsWeight && strengthPreview.ehp === ehpWeight ? strengthPreview : null;
  useEffect(() => {
    if (!build || importing || running || searchMode === "all" || currentPreview) return;
    const slots = build.items.map((item) => item.slot).filter((slot) => searchableSlots(build).includes(slot));
    let live = true;
    const update = (strengths: Record<string, SlotStrength>, failed = false) => {
      if (live) setStrengthPreview({ build, dps: dpsWeight, ehp: ehpWeight, strengths, failed });
    };
    const timer = setTimeout(() => {
      if (!slots.length) {
        update({});
        return;
      }
      invoke<Record<string, SlotStrength>>("slot_strengths", { slots, dpsWeight, ehpWeight })
        .then((strengths) => update(strengths))
        .catch(() => update({}, true));
    }, 200);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [build, currentPreview, dpsWeight, ehpWeight, importing, running, searchMode]);

  function setSearchMode(mode: SearchMode) {
    setSearchPreferences((cur) => ({ ...cur, mode }));
    localStorage.setItem(SEARCH_MODE_KEY, mode);
  }

  function setFocusedCount(value: number) {
    const count = focusCount(value);
    setSearchPreferences((cur) => ({ ...cur, count }));
    localStorage.setItem(FOCUS_COUNT_KEY, String(count));
  }
  // A new item analysis (hotkey in the game) brings the oracle tab forward.
  const oracle = useOracle();
  useEffect(() => {
    if (oracle.status === "reading") setView("oracle");
  }, [oracle.status]);

  useEffect(() => {
    const updateAuth = ({ loggedIn }: { loggedIn: boolean }) => {
      authRevision.current += 1;
      setLoggedIn(loggedIn);
      setSessionLost(false);
    };
    invoke<{ loggedIn: boolean }>("auth_status").then(updateAuth).catch(() => {});
    const un = listen<{ loggedIn: boolean }>("auth", ({ payload }) => updateAuth(payload));
    return () => {
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    const saved = invoke<{ league: string; hotkey: string }>("oracle_options").catch(() => null);
    saved.then((o) => o?.hotkey && setHotkey(o.hotkey));
    Promise.all([invoke<string[]>("list_leagues"), saved])
      .then(([ls, o]) => {
        setLeagues(ls);
        setLeague((cur) => cur || (o?.league && ls.includes(o.league) ? o.league : ls[0]) || "Standard");
      })
      .catch(() => {
        setLeagues(["Standard"]);
        setLeague("Standard");
      });
  }, []);

  // Real prices of the chosen league (poe.ninja); the rough table until they arrive.
  useEffect(() => {
    if (!league) return;
    invoke("set_league", { league }).catch(() => {});
    setRatesInfo(null);
    let live = true;
    invoke<RatesInfo>("currency_rates", { league })
      .then((r) => {
        if (!live) return;
        setRatesInfo(r);
      })
      .catch((e) => {
        if (!live) return;
        // Sem cotação desta liga: a tabela padrão, nunca as cotações da liga anterior.
        invoke<Record<string, number>>("default_rates")
          .then((def) => {
            if (!live) return;
            setRatesInfo({
              league,
              rates: def,
              source: "tabela",
              updatedAt: null,
              divineInExalted: def.divine,
              error: String(e),
            });
          })
          .catch(() => {
            if (live) setError("Não foi possível carregar as cotações para a busca.");
          });
      });
    return () => {
      live = false;
    };
  }, [league]);

  // The hotkey can change in the item panel's settings.
  useEffect(() => {
    invoke<{ hotkey: string }>("oracle_options").then((o) => setHotkey(o.hotkey)).catch(() => {});
  }, [view]);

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
        case "sessionLost":
          setSessionLost(true);
          break;
        case "restartSlots":
          setUpgrades((u) => u.filter((item) => !p.slots.includes(item.slot)));
          break;
        case "result":
          setUpgrades((u) => [...u, p.upgrade]);
          break;
        case "slotDone":
          setWaiting(null);
          setSlotStatus((s) => ({
            ...s,
            [p.slot]: {
              message: p.message,
              state: "done",
              checked: p.checked,
              cached: p.cached,
            },
          }));
          break;
        case "slotError":
          setWaiting(null);
          setSlotStatus((s) => ({ ...s, [p.slot]: { message: p.message, state: "error" } }));
          break;
        case "done":
          // A busca pode terminar antes de concluir todos os espaços.
          setSlotStatus((s) =>
            Object.fromEntries(
              Object.entries(s).map(([k, v]) => [k,
                v.state === "queued" ? { message: "não buscado", state: "idle" }
                  : v.state === "running" ? { message: "busca interrompida", state: "error" } : v,
              ]),
            ),
          );
          setRunning(false);
          setWaiting(null);
          setCompletedSearches((n) => n + 1);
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

  // The hotkey with the app focused opens the item view. In the game, the global hotkey
  // copies the item and opens the floating panel.
  useEffect(() => {
    const parts = hotkey.toLowerCase().split("+");
    const key = parts[parts.length - 1];
    const onKey = (e: KeyboardEvent) => {
      const code = e.code.toLowerCase().replace(/^key|^digit/, "");
      if (code !== key) return;
      if (parts.includes("alt") !== e.altKey || parts.includes("ctrl") !== e.ctrlKey || parts.includes("shift") !== e.shiftKey) return;
      e.preventDefault();
      setView("oracle");
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [hotkey]);

  async function importBuild(command: "import_build" | "import_pob_file", args: Record<string, string>, key: string) {
    // Each listing of a search is simulated in the build loaded in PoB: a new build in the
    // middle would mix the two.
    if (running) {
      setError("Pare a busca de upgrades antes de trocar a build.");
      return;
    }
    setImporting(key);
    setError(null);
    try {
      const b = await invoke<BuildSummary>(command, args);
      setBuild(b);
      setTutorialOpen(false);
      setImportOpen(false);
      setSelected(searchableSlots(b));
      setPreferred([]);
      setUpgrades([]);
      setPins([]);
      setSlotStatus({});
      setSlotFilter("all");
    } catch (e) {
      setError(String(e));
    } finally {
      setImporting(null);
    }
  }
  const importCode = (code: string) => importBuild("import_build", { code }, "code");
  const importFile = (b: PobBuild) => importBuild("import_pob_file", { path: b.path }, b.path);

  // A build from PoB's folder: notice when PoB saves it again (a new character import,
  // a new item) and offer to load the new version.
  useEffect(() => {
    setSavedAgain(false);
    const src = build?.source;
    if (!src?.modified) return;
    const check = () =>
      invoke<number | null>("pob_build_modified", { path: src.path })
        .then((m) => setSavedAgain(m != null && m !== src.modified))
        .catch(() => {});
    const t = setInterval(check, 5000);
    window.addEventListener("focus", check);
    return () => {
      clearInterval(t);
      window.removeEventListener("focus", check);
    };
  }, [build]);

  // Presets: the weights and the enemy PoB calculates against, for what the player is doing.
  const [preset, setPreset] = useState<PresetId>("pob");
  const [presetBusy, setPresetBusy] = useState(false);
  // O que valia quando a busca começou: rótulo do ponto do histórico e pesos usados para classificar o snapshot.
  const searchSetup = useRef<{ label: string; priority: string; rank: RankOptions; buildLevel?: number; histKey: string; authRevision: number } | null>(null);
  async function applyPreset(p: Preset) {
    if (running || importing || presetBusy) return;
    if (p.id === preset) {
      setDpsWeight(p.dps);
      setEhpWeight(p.ehp);
      return;
    }
    setPresetBusy(true);
    try {
      const b = await invoke<BuildSummary>("set_enemy", { enemy: p.enemy });
      setBuild((old) => (old ? { ...old, ...b, source: old.source } : b));
      // The list was simulated against the other enemy: its numbers no longer hold.
      setUpgrades([]);
      setSlotStatus({});
      setSlotFilter("all");
      setPreset(p.id);
      setDpsWeight(p.dps);
      setEhpWeight(p.ehp);
      setError(null);
    } catch (e) {
      setError(String(e));
    } finally {
      setPresetBusy(false);
    }
  }

  async function startAnalysis(slots = plannedSlots) {
    if (running || !searchReady || !histKey || !slots.length) return;
    if (!(dpsWeight > 0) && !(ehpWeight > 0)) {
      setError("Dê algum peso ao dano ou à defesa: com os dois em 0 nenhum item ganha nada.");
      return;
    }
    // O setup vale o da hora em que a busca começou: mexer nos pesos durante ela não muda a consulta.
    searchSetup.current = { label: searchLabel, priority: prioritySetup, rank: rankOptions, buildLevel: build?.level, histKey, authRevision: authRevision.current };
    setUpgrades([]);
    setSessionLost(false);
    setSlotFilter("all");
    setSlotStatus(Object.fromEntries(slots.map((s) => [s, { message: "na fila", state: "queued" as const }])));
    setError(null);
    const options: AnalysisOptions = {
      league,
      slots,
      dpsWeight,
      ehpWeight,
      listingsPerSlot: Math.min(100, Math.max(1, Math.trunc(listingsPerSlot))),
      maxPriceEx: maxPriceEx > 0 ? maxPriceEx : null,
      walletLimit,
      defenseTargets: targets,
      minGain,
      rates,
    };
    try {
      setRunning(true);
      await invoke("start_analysis", { options });
    } catch (e) {
      searchSetup.current = null;
      setSlotStatus({});
      setRunning(false);
      setError(String(e));
    }
  }

  const targets = useMemo(
    () =>
      build
        ? {
            goals: { life: lifeGoal, energyShield: esGoal, chaosRes: chaosGoal },
            base: { life: build.stats.Life ?? 0, energyShield: build.stats.EnergyShield ?? 0, chaosRes: build.stats.ChaosResist ?? 0 },
          }
        : undefined,
    [build, lifeGoal, esGoal, chaosGoal],
  );
  const wallet: Wallet = { divine: walletDivines, exalted: walletExalts, chaos: walletChaos };
  const walletTotalEx = walletEx(wallet, rates, divineEx);
  const walletTotal = walletTotalEx / divineEx;
  const budgetEx = budgetDiv * divineEx;
  const maxPriceEx = searchPriceLimit(budgetEx, walletTotalEx);
  const walletLimit = walletSearchLimit(wallet, budgetEx, walletTotalEx);
  const itemBudget = maxPriceEx === budgetEx ? budgetDiv : walletTotal;
  const searchLabel = `${preset}|${itemBudget}|${dpsWeight}|${ehpWeight}|${minGain}`;
  const prioritySetup = searchPriorityKey([build?.buildId, build?.level, league, searchLabel, loggedIn, lifeGoal, esGoal, chaosGoal, divineEx, walletLimit], rates, maxPriceEx);
  const rankOptions = useMemo<RankOptions>(
    () => ({ divineEx, budgetDiv: itemBudget, minGain, sort: sortMode, weights: { dps: dpsWeight, ehp: ehpWeight }, targets }),
    [divineEx, itemBudget, minGain, sortMode, dpsWeight, ehpWeight, targets],
  );
  const ranked = useMemo(
    // The weights re-weigh the list live: no new search needed to favour damage or defence.
    () => rankUpgrades(upgrades, rankOptions),
    [upgrades, rankOptions],
  );
  const comparison = pins.map(({ key, upgrade, preset: pinnedPreset }) => {
    const live = ranked.find((u) => u.slot === upgrade.slot && listingKey(u) === key);
    const listing = live ?? upgrade;
    const result = live ?? (pinnedPreset === preset
      ? rankUpgrades([upgrade], { ...rankOptions, targets: undefined })[0]
      : undefined);
    return { key, listing, result };
  });
  // The whole purchase is limited by the wallet when the player filled it in, else by the budget.
  const planBudget = walletTotal > 0 ? walletTotal : budgetDiv;
  const plan = useMemo(() => bestPlan(ranked, planBudget, targets), [ranked, planBudget, targets]);
  // Price history per slot: each finished search adds a point (cheapest upgrade, biggest gain).
  const histKey = build ? historyKey(league, build) : null;
  const [historyState, setHistory] = useState<{ key: string; points: PricePoint[] } | null>(null);
  const history = historyState?.key === histKey ? historyState.points : NO_HISTORY;
  useEffect(() => setHistory(histKey ? { key: histKey, points: loadHistory(histKey) } : null), [histKey]);
  useEffect(() => {
    const setup = searchSetup.current;
    searchSetup.current = null;
    if (completedSearches && setup && setup.authRevision === authRevision.current) {
      // Only slots searched to the end: a stopped search saw part of the market, and its
      // cheapest find would read as a price change next time. The point ignores the player's
      // list filters (minimum gain, dominated items), so two searches compare like for like;
      // what changes what the trade returns (budget, weights, enemy) goes in its setup.
      const complete = new Set(Object.entries(slotStatus).filter(([, v]) => v.state === "done" && !v.cached).map(([k]) => k));
      if (complete.size) {
        const fresh = upgrades.filter((u) => complete.has(u.slot));
        const all = rankUpgrades(fresh, { ...setup.rank, budgetDiv: 0, minGain: 0, sort: "value", targets: undefined });
        const now = Date.now();
        const points = snapshot(all, now, setup.label);
        const priority = rankUpgrades(fresh, { ...setup.rank, sort: "value" });
        const h = addPoints(loadHistory(setup.histKey), withSearchPriority(points, [...complete], priority, now, setup.label, setup.priority, setup.buildLevel), now);
        saveHistory(setup.histKey, h);
        if (setup.histKey === histKey) setHistory({ key: histKey, points: h });
      }
    }
    // Only the end of a search records; the list re-sorting afterwards does not.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [completedSearches]);
  const priceTrends = useMemo(() => trends(history), [history]);

  const shown = useMemo(
    () => ranked.filter((u) => slotFilter === "all" || u.slot === slotFilter),
    [ranked, slotFilter],
  );
  const found = useMemo(() => {
    const m: Record<string, number> = {};
    for (const u of ranked) if (!u.hidden) m[u.slot] = (m[u.slot] ?? 0) + 1;
    return m;
  }, [ranked]);
  const resultSlots = SLOT_ORDER.filter((s) => found[s]);
  const visibleCount = ranked.filter((u) => !u.hidden).length;
  // A lista é reclassificada quando os pesos ou filtros mudam.
  const upgradesIn = (slot: string) => ranked.filter((u) => u.slot === slot && !u.hidden).length;
  const slotOutcome = (checked: number, found: number) => {
    const sample = checked === 1 ? "1 anúncio simulado" : `${checked} anúncios simulados`;
    return `${sample} · ${found} upgrade${found === 1 ? "" : "s"} nos filtros atuais`;
  };

  const searchable = build ? searchableSlots(build) : [];
  const eligible = selected.filter((slot) => searchable.includes(slot));
  const suggested = build?.buildId ? recommendedSlot(history, eligible, prioritySetup, Date.now()) : null;
  const focused = chooseFocusedSlots(eligible, build?.items ?? [], currentPreview?.strengths ?? {},
    focusedCount, build?.level, suggested, preferred);
  const preparingFocus = searchMode === "focused" && !currentPreview && eligible.length > 0;
  const plannedSlots = searchMode === "all" ? eligible : preparingFocus ? [] : focused.map(({ slot }) => slot);
  const searchReady = !!league && !importing && !presetBusy && ratesInfo?.league === league;
  const tracked = Object.values(slotStatus);
  const completedSlots = useMemo(() => new Set(Object.keys(slotStatus).filter((slot) => slotStatus[slot].state === "done")), [slotStatus]);
  const completed = tracked.filter((t) => t.state === "done").length;
  const finished = completed + tracked.filter((t) => t.state === "error").length;
  const cached = tracked.filter((t) => t.cached).length;
  const current = Object.entries(slotStatus).find(([, v]) => v.state === "running");

  function changeLeague(next: string) {
    if (running || next === league) return;
    setUpgrades([]);
    setPins([]);
    setSlotStatus({});
    setSlotFilter("all");
    setLeague(next);
  }

  function toggleSlot(slot: string) {
    if (!build || running || !searchable.includes(slot) || preparingFocus) return;
    if (plannedSlots.includes(slot)) {
      setSelected((cur) => cur.filter((s) => s !== slot));
      setPreferred((cur) => cur.filter((s) => s !== slot));
    } else {
      setSelected((cur) => cur.includes(slot) ? cur : [...cur, slot]);
      if (searchMode === "focused") setPreferred((cur) => [slot, ...cur.filter((s) => s !== slot)]);
    }
  }

  return (
    <ArtProvider>
    <TooltipProvider>
      <div className="shell">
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
              Oráculo de itens <kbd>{hotkey}</kbd>
            </button>
            <button className={view === "flip" ? "on" : ""} onClick={() => { setFlipVisited(true); setView("flip"); }}>
              Oportunidades
            </button>
          </nav>
          <div className={`trade-seal ${loggedIn ? "on" : ""}`}>
            <span className="dot" />
            <span className="ts-text">
              <b>{loggedIn && sessionLost ? "Login não reconhecido" : loggedIn ? "Conectado ao trade" : "Sem login no trade"}</b>
              <span>{loggedIn && !sessionLost ? "busca ponderada" : sessionLost ? "busca simples · entre de novo" : "busca simples"}</span>
            </span>
            {loggedIn ? (
              <button className="btn quiet small" disabled={running} onClick={() => {
                authRevision.current += 1;
                invoke<{ loggedIn: boolean }>("logout").then((a) => setLoggedIn(a.loggedIn)).catch((e) => setError(String(e)));
              }}>
                Sair
              </button>
            ) : (
              <button className="btn quiet small" disabled={running} onClick={() => invoke("open_login").catch((e) => setError(String(e)))}>
                <Glyph.Key /> Entrar
              </button>
            )}
          </div>
        </header>

        <UpdateBanner />

        {flipVisited && (
          <main className="single" style={{ display: view === "flip" ? undefined : "none" }}>
            <Opportunities leagues={leagues} league={league} setLeague={changeLeague} leagueLocked={running} />
          </main>
        )}
        {view === "oracle" ? (
          <main className="single">
            <ItemOracle hasBuild={!!build} />
          </main>
        ) : view === "upgrades" && (
          <main className="layout">
            <aside className="left">
              <PaperDoll
                items={build?.items ?? []}
                selected={plannedSlots}
                searchable={searchable}
                status={slotStatus}
                found={found}
                locked={!build || running || preparingFocus}
                focus={slotFilter}
                onToggle={toggleSlot}
                onFocus={setSlotFilter}
              />
              {build && (
                <div className="doll-actions">
                  <span className="muted small">
                    <b className="gold">{eligible.length}</b> de {searchable.length} espaços disponíveis
                  </span>
                  <span className="spacer" />
                  <button className="link" disabled={running} onClick={() => { setSelected(searchable); setPreferred([]); }}>Todos</button>
                  <button className="link" disabled={running} onClick={() => { setSelected([]); setPreferred([]); }}>Nenhum</button>
                </div>
              )}
              {!build && <p className="doll-hint muted small">Importe uma build para ver o seu equipamento aqui.</p>}
              {build && <Legend />}
            </aside>

            <div className="right">
              {(!build || importOpen) && (
                <ImportPanel
                  compact={!!build}
                  importing={importing}
                  error={build ? null : error}
                  onImportCode={importCode}
                  onImportFile={importFile}
                  onCancel={build ? () => setImportOpen(false) : undefined}
                  tutorialOpen={tutorialOpen}
                  onToggleTutorial={() => setTutorialOpen((o) => !o)}
                />
              )}

              {build && savedAgain && build.source && (
                <div className="resaved">
                  <Glyph.Scroll />
                  <span>
                    Você salvou <b>{build.source.name}</b> de novo no Path of Building.
                  </span>
                  <button
                    className="btn small"
                    disabled={running || !!importing}
                    onClick={() => importBuild("import_pob_file", { path: build.source!.path }, build.source!.path)}
                  >
                    {importing ? "Lendo build…" : "Atualizar build"}
                  </button>
                </div>
              )}

              {build && <BuildHeader build={build} onChangeBuild={() => setImportOpen((o) => !o)} />}

              {build && (
                <section className="ritual panel">
                  <details className="upgrade-detail search-settings">
                    <summary>Configurar busca <span className="muted">· {league} · {PRESETS.find((p) => p.id === preset)?.label}
                      {itemBudget > 0 && <> · até {fmtDiv(itemBudget, divineEx)} por item</>}
                    </span></summary>
                    <div className="search-fields detail-body">
                      <div className="ritual-row presets" role="radiogroup" aria-label="Foco">
                        <span className="field-label">Foco</span>
                        {PRESETS.map((p) => (
                          <button
                            key={p.id}
                            role="radio"
                            aria-checked={preset === p.id}
                            className={`btn small ${preset === p.id ? "on" : "ghost"}`}
                            title={p.title}
                            disabled={running || !!importing || presetBusy}
                            onClick={() => applyPreset(p)}
                          >
                            {p.label}
                          </button>
                        ))}
                      </div>
                      <div className="ritual-row">
                        <label className="field">
                          <span className="field-label">Liga</span>
                          <select value={league} onChange={(e) => changeLeague(e.target.value)} disabled={running}>
                            {leagues.map((l) => (
                              <option key={l}>{l}</option>
                            ))}
                          </select>
                        </label>
                        <Weight label="Peso do dano" icon={<Glyph.Dps />} value={dpsWeight} onChange={setDpsWeight} cls="dps" />
                        <Weight label="Peso da defesa" icon={<Glyph.Ehp />} value={ehpWeight} onChange={setEhpWeight} cls="def" />
                      </div>
                      <div className="ritual-row">
                        <NumField
                          label="Orçamento"
                          hint="0 = sem limite"
                          suffix="div"
                          value={budgetDiv}
                          onChange={setBudgetDiv}
                          disabled={running}
                        />
                        <NumField label="Ganho mínimo" suffix="%" value={minGain} onChange={setMinGain} />
                        <NumField label="Anúncios por espaço" hint="1 a 100" suffix="" value={listingsPerSlot} onChange={setListingsPerSlot} disabled={running} />
                        <label className="field">
                          <span className="field-label">Modo de busca</span>
                          <select value={searchMode} onChange={(e) => setSearchMode(e.target.value === "all" ? "all" : "focused")} disabled={running}>
                            <option value="focused">Focada</option>
                            <option value="all">Completa</option>
                          </select>
                        </label>
                        <label className="field">
                          <span className="field-label">Espaços na busca focada</span>
                          <select value={focusedCount} onChange={(e) => setFocusedCount(Number(e.target.value))} disabled={running}>
                            {SEARCHABLE.map((slot, index) => <option key={slot}>{index + 1}</option>)}
                          </select>
                        </label>
                        <span className="muted small budget-hint">
                          Ganho mínimo de {fmtNum(minGain)}% na lista.
                        </span>
                      </div>
                      <div className="ritual-row">
                        <NumField label="Carteira" hint="divines que você tem" suffix="div" value={walletDivines} onChange={setWalletDivines} />
                        <NumField label="Exalts" hint="que você tem" suffix="ex" value={walletExalts} onChange={setWalletExalts} />
                        <NumField label="Chaos" hint="que você tem" suffix="chaos" value={walletChaos} onChange={setWalletChaos} />
                        <span className="muted small budget-hint">
                          {walletTotal > 0
                            ? `Carteira ≈ ${fmtDiv(walletTotal, divineEx)} no total.`
                            : "Carteira vazia · usa o orçamento."}
                        </span>
                      </div>
                      <div className="ritual-row">
                        <NumField label="Vida mínima" hint="0 = sem meta" suffix="" value={lifeGoal} onChange={setLifeGoal} />
                        <NumField label="Escudo mínimo" hint="0 = sem meta" suffix="" value={esGoal} onChange={setEsGoal} />
                        <NumField label="Res. caos mínima" hint="0 = sem meta" suffix="%" value={chaosGoal} onChange={setChaosGoal} />
                        <span className="muted small budget-hint">
                          Atual · {fmtNum(build.stats.Life ?? 0, 0)} de vida · {fmtNum(build.stats.EnergyShield ?? 0, 0)} de escudo de energia · {fmtNum(build.stats.ChaosResist ?? 0, 0)}% res. caos
                        </span>
                      </div>
                      {ratesInfo && (
                        <span className={`rates-line small ${ratesInfo.source === "tabela" ? "warn" : "muted"}`} title={ratesInfo.error ?? undefined}>
                          {ratesInfo.source === "tabela"
                            ? "Cotação aproximada"
                            : <>Cotação {SOURCE_LABEL[ratesInfo.source] ?? ratesInfo.source} {ago(ratesInfo.updatedAt)} · 1 div = {fmtNum(ratesInfo.divineInExalted)} ex</>}
                        </span>
                      )}
                    </div>
                  </details>
                  {searchMode === "focused" && (
                    <p className="muted small" aria-live="polite">
                      {preparingFocus ? "Avaliando o equipamento no PoB…"
                        : focused.length ? <>Busca focada · {focused.map(({ slot, reason }) => `${SLOT_LABELS[slot]} (${reason})`).join(", ")}
                          {currentPreview?.failed && " · Avaliação parcial do equipamento"}</>
                          : "Marque espaços para a busca focada."}
                    </p>
                  )}
                  <div className="ritual-go">
                    {tracked.length > 0 ? (
                      <div className={`progress ${running ? "live" : ""}`}>
                        <div className="pbar"><i style={{ width: `${(finished / tracked.length) * 100}%` }} /></div>
                        <span className="ptext">
                          {waiting ? (
                            <><Glyph.Hourglass className="spin-slow" /> {waitMessage(waiting)} <span className="muted">{WAIT_HINT}</span></>
                          ) : running && current ? (
                            <><span className="pulse-dot" /> {SLOT_LABELS[current[0]] ?? current[0]}: {current[1].message}</>
                          ) : running ? (
                            <><span className="pulse-dot" /> Preparando a busca…</>
                          ) : (
                            <>
                              {visibleCount} upgrade{visibleCount === 1 ? "" : "s"} nos filtros atuais
                              {completed < tracked.length && <> · {completed} de {tracked.length} espaços concluídos</>}
                            </>
                          )}
                        </span>
                        <span className="pcount">{finished}/{tracked.length}</span>
                      </div>
                    ) : (
                      <span className="muted small go-hint">
                        {plannedSlots.length} {plannedSlots.length === 1 ? "espaço na busca" : "espaços na busca"}
                      </span>
                    )}
                    {running ? (
                      <button className="btn danger" onClick={() => invoke("cancel_analysis")}>
                        Parar busca
                      </button>
                    ) : (
                      <button
                        className="btn primary"
                        onClick={() => startAnalysis()}
                        // Not while the build or the enemy is being reloaded, nor before the
                        // league's own prices are in (the budget is sent in exalts).
                        disabled={!plannedSlots.length || !searchReady}
                      >
                        <Glyph.Eye /> {searchMode === "all" ? "Buscar em todos os espaços" : "Buscar upgrades"}
                      </button>
                    )}
                  </div>
                  {!running && (
                    <div className="search-actions">
                      {searchMode === "focused" ? (
                        <button className="btn small" disabled={!searchReady || !eligible.length} onClick={() => {
                          setSearchMode("all");
                          void startAnalysis(eligible);
                        }}>Buscar em todos os espaços</button>
                      ) : (
                        <button className="btn small" onClick={() => setSearchMode("focused")}>Voltar à busca focada</button>
                      )}
                      {cached > 0 && <UpgradeNotice>Busca em cache · {cached} {cached === 1 ? "espaço" : "espaços"}</UpgradeNotice>}
                      {suggested && (
                        <button className="btn small" disabled={!searchReady} onClick={() => startAnalysis([suggested])}>
                          Priorizar {SLOT_LABELS[suggested] ?? suggested}
                        </button>
                      )}
                      {finished > 0 && plannedSlots.length > 0 && (
                        <button className="btn small ghost" disabled={!searchReady} onClick={() => startAnalysis()}>
                          Atualizar resultados
                        </button>
                      )}
                    </div>
                  )}
                  {tracked.length > 0 && finished > 0 && (
                    <details className="upgrade-detail">
                      <summary>Detalhes da busca{finished > completed && <span className="warn"> · {finished - completed} com erro</span>}</summary>
                      <ul className="slot-outcomes">
                        {Object.entries(slotStatus)
                          .filter(([, v]) => v.state === "done" || v.state === "error")
                          .map(([slot, v]) => (
                            <li key={slot} className={v.state}>
                              <b>{SLOT_LABELS[slot] ?? slot}</b> · {v.checked ? slotOutcome(v.checked, upgradesIn(slot)) : v.message}
                              {!!v.checked && !!v.message && <>. {v.message}</>}
                              {v.cached && <> · cache</>}
                            </li>
                          ))}
                      </ul>
                    </details>
                  )}
                  {error && build && <span className="error">{error}</span>}
                </section>
              )}

              {(upgrades.length > 0 || comparison.length > 0 || build?.assumptions?.nextResistancePenalty != null) && (
                <UpgradeList
                  key={JSON.stringify([build?.buildId, league, preset])}
                  liveRates={!!ratesInfo && ratesInfo.source !== "tabela"}
                  upgrades={shown}
                  candidates={upgrades}
                  completedSlots={completedSlots}
                  build={build}
                  filter={slotFilter}
                  setFilter={setSlotFilter}
                  slots={resultSlots}
                  sort={sortMode}
                  setSort={setSortMode}
                  plan={slotFilter === "all" ? plan : null}
                  budgetDiv={itemBudget}
                  planBudget={planBudget}
                  wallet={walletTotal > 0 ? wallet : null}
                  minGain={minGain}
                  divineEx={divineEx}
                  league={league}
                  weights={{ dps: dpsWeight, ehp: ehpWeight }}
                  goals={targets?.goals}
                  simulationPaused={running || !!importing || presetBusy}
                  trends={priceTrends}
                  comparison={comparison}
                  scenario={PRESETS.find((p) => p.id === preset)?.label ?? "Como no PoB"}
                  buildLevel={build?.level}
                  onCompare={(upgrade) => setPins((current) => togglePin(current, { key: listingKey(upgrade), upgrade, preset }))}
                  onClearComparison={() => setPins([])}
                />
              )}

              {build && upgrades.length === 0 && running && (
                <section className="scrying panel">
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
    </ArtProvider>
  );
}

type PresetId = "pob" | "campaign" | "maps" | "bosses";
type Preset = { id: PresetId; label: string; title: string; dps: number; ehp: number; enemy: string | null };

/**
 * What the player is doing decides what an upgrade is worth: in the campaign and in maps the
 * numbers are against normal monsters (PoB's default is a pinnacle boss), in maps defence counts
 * as much as damage, and against bosses damage counts most.
 */
const PRESETS: Preset[] = [
  { id: "pob", label: "Como no PoB", title: "O inimigo e as opções que a build traz do Path of Building", dps: 1, ehp: 0.5, enemy: null },
  { id: "campaign", label: "Campanha", title: "Contra monstros normais; o dano pesa mais", dps: 1, ehp: 0.5, enemy: "None" },
  { id: "maps", label: "Mapas", title: "Contra monstros normais; dano e defesa pesam igual", dps: 1, ehp: 1, enemy: "None" },
  { id: "bosses", label: "Chefes", title: "Contra um chefe pináculo; o dano pesa bem mais", dps: 1.5, ehp: 0.5, enemy: "Pinnacle" },
];

function searchableSlots(build: BuildSummary) {
  return SEARCHABLE.filter((slot) => slot !== "Weapon 2" || build.canSearchOffhand !== false);
}

/** A number kept in localStorage. */
function useStored(key: string, initial: number): [number, (v: number) => void] {
  const [v, setV] = useState(() => {
    const raw = localStorage.getItem(key);
    const n = raw == null ? NaN : Number(raw);
    return Number.isFinite(n) ? n : initial;
  });
  return [
    v,
    (n: number) => {
      setV(n);
      localStorage.setItem(key, String(n));
    },
  ];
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
    <section className="legend panel">
      <div className="legend-rarity">
        {(["normal", "magic", "rare", "unique"] as const).map((r) => (
          <span key={r} style={{ color: RARITY_COLOR[r] }}>{RARITY_NAME[r]}</span>
        ))}
      </div>
      <p>Clique num item para tirá-lo ou incluí-lo na busca; itens apagados ficam de fora. O número no canto mostra quantos upgrades vieram e filtra a lista.</p>
    </section>
  );
}

const RARITY_NAME = { normal: "Normal", magic: "Mágico", rare: "Raro", unique: "Único" };

export default App;
