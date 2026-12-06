import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ItemPanel, ItemPanelWaiting } from "./ItemPanel";
import { Glyph, Sigil } from "../ui/icons";
import { analyzeText, resetOracle, useOracle } from "../lib/oracle";
import type { AlertOptions } from "../lib/watch";
import { AlertStrip, VendorSearchCard } from "./Watch";
import { SLOT_LABELS } from "../lib/format";

interface OracleOptions {
  dpsWeight: number;
  ehpWeight: number;
  moveWeight: number;
  rates: Record<string, number>;
  hotkey: string;
  league: string;
  regexHotkey: string;
  gameLang: string;
  alerts: AlertOptions;
}

/**
 * The item panel (Alt+D on an item in the game): price, whether to equip it, crafting odds and
 * a search for similar items, all at once.
 */
export function ItemOracle({ hasBuild }: { hasBuild: boolean }) {
  const s = useOracle();
  const [paste, setPaste] = useState("");
  const [opts, setOpts] = useState<OracleOptions | null>(null);
  const [optsMsg, setOptsMsg] = useState<string | null>(null);
  const confirmed = useRef<Promise<OracleOptions | null>>(Promise.resolve(null));

  useEffect(() => {
    confirmed.current = invoke<OracleOptions>("oracle_options").then((options) => {
      setOpts(options);
      return options;
    }).catch(() => null);
  }, []);

  function saveOptions(changes: Partial<Omit<OracleOptions, "alerts">> & { alerts?: Partial<AlertOptions> }) {
    confirmed.current = confirmed.current.then(async (current) => {
      if (!current) return null;
      const options = { ...current, ...changes, alerts: { ...current.alerts, ...changes.alerts } };
      try {
        const saved = await invoke<OracleOptions>("set_oracle_options", { options });
        setOpts(saved);
        setOptsMsg(null);
        return saved;
      } catch (e) {
        const restored = await invoke<OracleOptions>("oracle_options").catch(() => current);
        setOpts(restored);
        setOptsMsg(String(e));
        return restored;
      }
    });
  }

  const hotkey = opts?.hotkey ?? "Alt+D";
  const keys = hotkey.split("+");

  if (s.status !== "idle" && (s.result || s.price.status === "done" || s.status === "error")) {
    return (
      <div className="oracle-page">
        <AlertStrip />
        <div className="oracle-toolbar">
          <span className="muted small">
            {s.result ? <>Item lido {s.result.lang === "pt-BR" ? "do jogo em português" : "do jogo"}. </> : s.waystone ? <>Waystone lida. </> : null}
            Aperte {keys.map((k, i) => <span key={k}>{i > 0 && "+"}<kbd>{k}</kbd></span>)} em outro item para trocar.
          </span>
          <span className="spacer" />
          <button className="btn quiet small" onClick={resetOracle}>Colar outro item</button>
        </div>
        <ItemPanel state={s} />
      </div>
    );
  }
  if (s.status === "reading") {
    return (
      <section className="oracle panel">
        <ItemPanelWaiting />
      </section>
    );
  }

  return (
    <section className="oracle panel">
      <AlertStrip />
      <div className="plaque"><span>Oráculo de itens</span></div>
      <div className="oracle-body">
        <Sigil className="oracle-sigil" />
        <h2>Aponte para um item no jogo e aperte {keys.map((k, i) => <span key={k}>{i > 0 && "+"}<kbd>{k}</kbd></span>)}</h2>
        <p className="muted">
          Uma tecla e tudo aparece junto: quanto o item vale no trade, se ele é melhor que o que você usa (DPS, vida e
          resistências), o que o craft pode fazer com ele e um atalho para buscar itens parecidos.
          {!hasBuild && <> <b className="gold">Importe sua build</b> para comparar com o seu equipamento.</>}
        </p>

        <div className="oracle-paste">
          <label className="field-label" htmlFor="item-text">Ou cole o texto do item (Ctrl+Alt+C no jogo)</label>
          <div className="inscription">
            <textarea
              id="item-text"
              rows={5}
              spellCheck={false}
              value={paste}
              onChange={(e) => setPaste(e.target.value)}
              placeholder={"Classe do Item: Botas\nRaridade: Raro\n…"}
            />
          </div>
          <div className="row">
            <button className="btn primary" disabled={!paste.trim()} onClick={() => analyzeText(paste)}>
              <Glyph.Eye /> Consultar o Oráculo
            </button>
          </div>
        </div>

        <VendorSearchCard hotkey={opts?.regexHotkey ?? "Alt+R"} hasBuild={hasBuild} />

        {opts && (
          <details className="oracle-settings">
            <summary>Ajustes do Oráculo</summary>
            <div className="settings-grid">
              <HotkeyField label="Atalho do item" value={opts.hotkey} onChange={(hotkey) => saveOptions({ hotkey })} />
              <HotkeyField label="Atalho do vendedor" value={opts.regexHotkey} onChange={(regexHotkey) => saveOptions({ regexHotkey })} />
              <label className="field">
                <span className="field-label">Peso do dano <b>{opts.dpsWeight.toFixed(1)}</b></span>
                <input type="range" min="0" max="2" step="0.1" value={opts.dpsWeight} onChange={(e) => saveOptions({ dpsWeight: +e.target.value })} />
              </label>
              <label className="field">
                <span className="field-label">Peso da defesa <b>{opts.ehpWeight.toFixed(1)}</b></span>
                <input type="range" min="0" max="2" step="0.1" value={opts.ehpWeight} onChange={(e) => saveOptions({ ehpWeight: +e.target.value })} />
              </label>
              <label className="field">
                <span className="field-label">Peso da velocidade <b>{opts.moveWeight.toFixed(1)}</b></span>
                <input type="range" min="0" max="2" step="0.1" value={opts.moveWeight} onChange={(e) => saveOptions({ moveWeight: +e.target.value })} />
              </label>
            </div>
            <AlertSettings value={opts.alerts} hasBuild={hasBuild} onChange={(alerts) => saveOptions({ alerts })} />
            {optsMsg && <span className="error small">{optsMsg}</span>}
            <p className="muted small">
              O padrão Alt+D dá para apertar só com a mão esquerda, sem tirar a direita do mouse. O atalho funciona com o jogo
              em janela ou em tela cheia em janela. Ele só envia o Ctrl+Alt+C do próprio jogo, uma
              vez por toque, e devolve o que estava na sua área de transferência. O atalho do vendedor só copia o texto da busca;
              nenhuma janela abre, para você colar direto no jogo.
            </p>
          </details>
        )}
      </div>
    </section>
  );
}

const MOD_KEYS = new Set(["Control", "Alt", "Shift", "Meta", "AltGraph"]);

/** Turns a key press into the shortcut text the backend registers ("Alt+D", "Ctrl+Shift+F2"). */
function comboOf(e: React.KeyboardEvent): string | null {
  if (MOD_KEYS.has(e.key)) return null;
  const code = e.code;
  const key = code.startsWith("Key") ? code.slice(3) : code.startsWith("Digit") ? code.slice(5) : code === "Backquote" ? "`" : code;
  const parts = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", key].filter(Boolean);
  return parts.join("+");
}

/** Click, press the keys, done. Warns when the keys need both hands or clash with the game. */
function HotkeyField({ label, value, onChange }: { label: string; value: string; onChange: (v: string) => void }) {
  const [recording, setRecording] = useState(false);
  const [pending, setPending] = useState<string | null>(null);
  const [warnings, setWarnings] = useState<string[]>([]);
  const shown = pending ?? value;
  useEffect(() => {
    invoke<string[]>("check_hotkey", { hotkey: shown }).then(setWarnings).catch(() => setWarnings([]));
  }, [shown]);
  return (
    <div className="field hotkey-field">
      <span className="field-label">{label}</span>
      <button
        className={`hotkey-input ${recording ? "rec" : ""}`}
        onClick={() => setRecording(true)}
        onBlur={() => { setRecording(false); setPending(null); }}
        onKeyDown={(e) => {
          if (!recording) return;
          e.preventDefault();
          if (e.key === "Escape") { setRecording(false); setPending(null); return; }
          const c = comboOf(e);
          if (!c) return;
          setPending(c);
          setRecording(false);
          if (c !== value) onChange(c);
          setTimeout(() => setPending(null), 50);
        }}
      >
        {recording ? "Aperte as teclas…" : shown.split("+").map((k, i) => <span key={k}>{i > 0 && "+"}<kbd>{k}</kbd></span>)}
      </button>
      {warnings.map((w) => <span key={w} className="hk-warn small"><Glyph.Warning /> {w}</span>)}
    </div>
  );
}

/** Cheap-upgrade alerts: off by default, slow on purpose (the trade site's limits are shared with Alt+D). */
function AlertSettings({ value, hasBuild, onChange }: { value: AlertOptions; hasBuild: boolean; onChange: (v: Partial<AlertOptions>) => void }) {
  const slots = Object.keys(SLOT_LABELS);
  return (
    <div className="alert-settings">
      <label className="check">
        <input type="checkbox" checked={value.enabled} onChange={(e) => onChange({ enabled: e.target.checked })} />
        <span>
          <b>Avisar quando aparecer upgrade barato</b>
          <span className="muted small"> O Oráculo olha o trade devagar, um espaço por vez, e mostra um aviso discreto aqui e no painel do item.{!hasBuild && " Precisa da build importada."}</span>
        </span>
      </label>
      {value.enabled && (
        <div className="settings-grid">
          <label className="field">
            <span className="field-label">Pagar no máximo (ex)</span>
            <input type="number" min="0.5" step="1" value={value.maxPriceEx} onChange={(e) => onChange({ maxPriceEx: +e.target.value || 1 })} />
          </label>
          <label className="field">
            <span className="field-label">Ganho mínimo <b>{value.minGain.toFixed(0)}</b></span>
            <input type="range" min="1" max="30" step="1" value={value.minGain} onChange={(e) => onChange({ minGain: +e.target.value })} style={{ "--p": `${((value.minGain - 1) / 29) * 100}%` } as React.CSSProperties} />
          </label>
          <label className="field">
            <span className="field-label">Olhar a cada</span>
            <select value={value.everyMinutes} onChange={(e) => onChange({ everyMinutes: +e.target.value })}>
              {[5, 10, 15, 30, 60].map((m) => <option key={m} value={m}>{m} min</option>)}
            </select>
          </label>
          <label className="field">
            <span className="field-label">Espaços</span>
            <select value={value.slots.length === 1 ? value.slots[0] : ""} onChange={(e) => onChange({ slots: e.target.value ? [e.target.value] : [] })}>
              <option value="">Todos da build</option>
              {slots.map((s) => <option key={s} value={s}>{SLOT_LABELS[s]}</option>)}
            </select>
          </label>
        </div>
      )}
      {value.enabled && (
        <p className="muted small">
          Ganho = % de DPS × peso do dano + % de vida efetiva × peso da defesa. Cada rodada faz uma busca por espaço, espera 20 s
          entre um e outro, pausa quando você usa o atalho do item e para até a próxima rodada se o trade pedir.
        </p>
      )}
    </div>
  );
}
