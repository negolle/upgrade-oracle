import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ItemPanel, ItemPanelWaiting } from "./ItemPanel";
import { Glyph, Sigil } from "../ui/icons";
import { analyzeText, resetOracle, useOracle } from "../lib/oracle";

interface OracleOptions {
  dpsWeight: number;
  ehpWeight: number;
  moveWeight: number;
  rates: Record<string, number>;
  hotkey: string;
  league: string;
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

  useEffect(() => {
    invoke<OracleOptions>("oracle_options").then(setOpts).catch(() => {});
  }, []);

  async function saveOptions(next: OracleOptions) {
    setOpts(next);
    try {
      setOpts(await invoke<OracleOptions>("set_oracle_options", { options: next }));
      setOptsMsg(null);
    } catch (e) {
      setOptsMsg(String(e));
    }
  }

  const hotkey = opts?.hotkey ?? "Alt+D";
  const keys = hotkey.split("+");

  if (s.status !== "idle" && (s.result || s.price.status === "done" || s.status === "error")) {
    return (
      <div className="oracle-page">
        <div className="oracle-toolbar">
          <span className="muted small">
            {s.result ? <>Item lido {s.result.lang === "pt-BR" ? "do jogo em português" : "do jogo"}. </> : null}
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

        {opts && (
          <details className="oracle-settings">
            <summary>Ajustes do Oráculo</summary>
            <div className="settings-grid">
              <HotkeyField value={opts.hotkey} onChange={(hotkey) => saveOptions({ ...opts, hotkey })} />
              <label className="field">
                <span className="field-label">Peso do dano <b>{opts.dpsWeight.toFixed(1)}</b></span>
                <input type="range" min="0" max="2" step="0.1" value={opts.dpsWeight} onChange={(e) => saveOptions({ ...opts, dpsWeight: +e.target.value })} />
              </label>
              <label className="field">
                <span className="field-label">Peso da defesa <b>{opts.ehpWeight.toFixed(1)}</b></span>
                <input type="range" min="0" max="2" step="0.1" value={opts.ehpWeight} onChange={(e) => saveOptions({ ...opts, ehpWeight: +e.target.value })} />
              </label>
              <label className="field">
                <span className="field-label">Peso da velocidade <b>{opts.moveWeight.toFixed(1)}</b></span>
                <input type="range" min="0" max="2" step="0.1" value={opts.moveWeight} onChange={(e) => saveOptions({ ...opts, moveWeight: +e.target.value })} />
              </label>
            </div>
            {optsMsg && <span className="error small">{optsMsg}</span>}
            <p className="muted small">
              O padrão Alt+D dá para apertar só com a mão esquerda, sem tirar a direita do mouse. O atalho funciona com o jogo
              em janela ou em tela cheia em janela. Ele só envia o Ctrl+Alt+C do próprio jogo, uma
              vez por toque, e devolve o que estava na sua área de transferência.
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
function HotkeyField({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [recording, setRecording] = useState(false);
  const [pending, setPending] = useState<string | null>(null);
  const [warnings, setWarnings] = useState<string[]>([]);
  const shown = pending ?? value;
  useEffect(() => {
    invoke<string[]>("check_hotkey", { hotkey: shown }).then(setWarnings).catch(() => setWarnings([]));
  }, [shown]);
  return (
    <div className="field hotkey-field">
      <span className="field-label">Atalho</span>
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
