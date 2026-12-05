import { useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { OracleReport } from "./views/OracleReport";
import { Glyph, Sigil } from "./ui/icons";
import { useOracle } from "./lib/oracle";
import { ArtProvider } from "./lib/art";
import "./theme.css";

/** The small always-on-top window that opens over the game when the hotkey is pressed. */
export default function Overlay() {
  const s = useOracle();
  const close = () => invoke("close_oracle_window");
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  return (
    <ArtProvider>
    <div className="overlay shell">
      <header className="overlay-bar" data-tauri-drag-region>
        <Sigil className="overlay-sigil" />
        <span className="overlay-title" data-tauri-drag-region>Oráculo de itens</span>
        <span className="spacer" data-tauri-drag-region />
        <kbd title="Fecha com Esc">Esc</kbd>
        <button className="icon-btn" onClick={close} aria-label="Fechar"><Glyph.Close /></button>
      </header>
      <div className="overlay-body">
        {s.status === "done" && <OracleReport result={s.result} compact />}
        {s.status === "reading" && (
          <div className="overlay-wait">
            <Sigil className="oracle-sigil reading" />
            <span className="muted">Lendo o item e simulando as moedas…</span>
          </div>
        )}
        {s.status === "error" && (
          <div className="overlay-wait">
            <div className="note bad"><Glyph.Warning /> {s.message}</div>
          </div>
        )}
        {s.status === "idle" && (
          <div className="overlay-wait">
            <span className="muted">Aponte para um item no jogo e aperte o atalho.</span>
          </div>
        )}
      </div>
    </div>
    </ArtProvider>
  );
}
