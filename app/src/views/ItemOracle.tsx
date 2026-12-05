import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { FrameCorners } from "./PaperDoll";
import { OracleReport } from "./OracleReport";
import { Glyph, Sigil } from "../ui/icons";
import { analyzeText, resetOracle, useOracle } from "../lib/oracle";

interface OracleOptions {
  dpsWeight: number;
  ehpWeight: number;
  moveWeight: number;
  rates: Record<string, number>;
  hotkey: string;
}

/**
 * The item oracle (Alt+P on an item in the game): reads the item, works out the odds of each
 * crafting currency and suggests the best path, watching the level requirement.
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

  const hotkey = opts?.hotkey ?? "Alt+P";
  const keys = hotkey.split("+");

  if (s.status === "done") {
    return (
      <div className="oracle-page">
        <div className="oracle-toolbar">
          <span className="muted small">
            Item lido {s.result.lang === "pt-BR" ? "do jogo em português" : "do jogo"}. Aperte {keys.map((k) => <kbd key={k}>{k}</kbd>)} em outro item para trocar.
          </span>
          <span className="spacer" />
          <button className="btn ghost small" onClick={resetOracle}>Colar outro item</button>
        </div>
        <OracleReport result={s.result} />
      </div>
    );
  }

  return (
    <section className="oracle frame">
      <FrameCorners />
      <div className="plaque"><span>Oráculo de itens</span></div>
      <div className="oracle-body">
        <Sigil className={`oracle-sigil ${s.status === "reading" ? "reading" : ""}`} />
        {s.status === "reading" ? (
          <h2>O Oráculo está lendo o item…</h2>
        ) : (
          <h2>Aponte para um item no jogo e aperte {keys.map((k, i) => <span key={k}>{i > 0 && "+"}<kbd>{k}</kbd></span>)}</h2>
        )}
        <p className="muted">
          O Oráculo copia o item (como o Ctrl+Alt+C do jogo), simula cada moeda de criação milhares de vezes e mostra a chance
          de ele virar um item excelente para a sua build, com a receita e os avisos de nível exigido.
          {!hasBuild && <> <b className="gold">Importe sua build</b> para as chances usarem o seu DPS e a sua defesa.</>}
        </p>
        {s.status === "error" && <div className="note bad"><Glyph.Warning /> {s.message}</div>}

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
            <button className="btn primary" disabled={!paste.trim() || s.status === "reading"} onClick={() => analyzeText(paste)}>
              <Glyph.Eye /> Consultar o Oráculo
            </button>
          </div>
        </div>

        {opts && (
          <details className="oracle-settings">
            <summary>Ajustes do Oráculo</summary>
            <div className="settings-grid">
              <label className="field">
                <span className="field-label">Atalho</span>
                <input
                  defaultValue={opts.hotkey}
                  onBlur={(e) => e.target.value.trim() && e.target.value !== opts.hotkey && saveOptions({ ...opts, hotkey: e.target.value.trim() })}
                />
              </label>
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
              O atalho funciona com o jogo em janela ou em tela cheia em janela. Ele só envia o Ctrl+Alt+C do próprio jogo, uma
              vez por toque, e devolve o que estava na sua área de transferência.
            </p>
          </details>
        )}
      </div>
    </section>
  );
}
