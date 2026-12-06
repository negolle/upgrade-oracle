import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { PobBuild, PobFolder } from "../lib/types";
import { ago } from "../lib/price";
import { Glyph } from "../ui/icons";
import { Tutorial } from "../Tutorial";

type Source = "pob" | "code";

/** How often the list of PoB builds is read again while it is on screen. */
const REFRESH_MS = 6000;

/**
 * Where a build comes from: a build saved by Path of Building on this computer (the
 * character imported there with the official login) or a pasted build code.
 */
export function ImportPanel({
  compact,
  importing,
  error,
  onImportCode,
  onImportFile,
  onCancel,
  tutorialOpen,
  onToggleTutorial,
}: {
  compact: boolean;
  importing: string | null;
  error: string | null;
  onImportCode: (code: string) => void;
  onImportFile: (build: PobBuild) => void;
  onCancel?: () => void;
  tutorialOpen: boolean;
  onToggleTutorial: () => void;
}) {
  const [folder, setFolder] = useState<PobFolder | null>(null);
  const [source, setSource] = useState<Source | null>(null);
  const [code, setCode] = useState("");
  const [filter, setFilter] = useState("");

  // Read PoB's builds folder now, again every few seconds and when the window comes back,
  // so a build saved in PoB shows up without doing anything here.
  useEffect(() => {
    let live = true;
    const load = () =>
      invoke<PobFolder>("pob_builds")
        .then((f) => live && setFolder(f))
        .catch(() => live && setFolder({ dir: null, builds: [] }));
    load();
    const t = setInterval(load, REFRESH_MS);
    window.addEventListener("focus", load);
    return () => {
      live = false;
      clearInterval(t);
      window.removeEventListener("focus", load);
    };
  }, []);

  // Start on the PoB list when it has builds, on the code box otherwise.
  const shown: Source = source ?? (folder && folder.builds.length > 0 ? "pob" : folder ? "code" : "pob");

  const builds = useMemo(() => {
    const q = filter.trim().toLowerCase();
    const all = folder?.builds ?? [];
    if (!q) return all;
    return all.filter((b) => [b.name, b.folder, b.className, b.ascendancy].some((v) => v?.toLowerCase().includes(q)));
  }, [folder, filter]);

  return (
    <section className={`import panel ${compact ? "compact" : ""}`}>
      {!compact && (
        <div className="import-hero">
          <h2>Descubra o próximo upgrade da sua build</h2>
          <p className="muted">
            Escolha a build que você salvou no Path of Building ou cole o código dela. O Oráculo lê o seu equipamento, busca
            no trade e simula cada item na sua build para mostrar o que vale cada exalt.
          </p>
        </div>
      )}

      <div className="import-tabs seg" role="tablist">
        <button className={shown === "pob" ? "on" : ""} onClick={() => setSource("pob")}>
          Builds do Path of Building
          {folder && folder.builds.length > 0 && <span className="count">{folder.builds.length}</span>}
        </button>
        <button className={shown === "code" ? "on" : ""} onClick={() => setSource("code")}>
          Colar código
        </button>
        {onCancel && (
          <button className="import-close" onClick={onCancel} title="Fechar">
            <Glyph.Close />
          </button>
        )}
      </div>

      {shown === "pob" ? (
        <div className="pob-pick">
          {!folder ? (
            <p className="muted small">Procurando as builds do Path of Building…</p>
          ) : !folder.dir ? (
            <div className="pob-empty">
              <b>Não achamos o Path of Building (PoE2) neste computador.</b>
              <span className="muted small">
                Instale o Path of Building Community (PoE2), salve uma build nele e ela aparece aqui sozinha. Enquanto isso,
                dá para usar “Colar código”.
              </span>
            </div>
          ) : folder.builds.length === 0 ? (
            <div className="pob-empty">
              <b>Nenhuma build salva no Path of Building ainda.</b>
              <span className="muted small">
                Importe o seu personagem no PoB e clique em Save. Ela aparece aqui na hora. O passo a passo está logo abaixo.
              </span>
            </div>
          ) : (
            <>
              {folder.builds.length > 6 && (
                <input
                  className="pob-filter"
                  value={filter}
                  onChange={(e) => setFilter(e.target.value)}
                  placeholder="Procurar por nome, pasta ou classe"
                  spellCheck={false}
                />
              )}
              <ul className="pob-list">
                {builds.map((b) => (
                  <li key={b.path}>
                    <button className="pob-row" disabled={!!importing} onClick={() => onImportFile(b)} title={b.path}>
                      <span className="pob-name">
                        {b.name}
                        {b.folder && <span className="pob-folder">{b.folder}</span>}
                      </span>
                      <span className="pob-sub">
                        {[b.ascendancy || b.className, b.level ? `nível ${b.level}` : null].filter(Boolean).join(" · ")}
                        {(b.ascendancy || b.className || b.level) && " · "}salva {ago(b.modified / 1000)}
                      </span>
                      <span className="btn small pob-go">
                        {importing === b.path ? "Lendo build…" : <><Glyph.Rune /> Importar</>}
                      </span>
                    </button>
                  </li>
                ))}
                {builds.length === 0 && <li className="muted small">Nenhuma build com “{filter}”.</li>}
              </ul>
              <p className="pob-dir muted small" title={folder.dir}>
                Da pasta do Path of Building. Salvou uma build nova lá? Ela aparece aqui sozinha.
              </p>
            </>
          )}
        </div>
      ) : (
        <div className="code-pick">
          <label htmlFor="code" className="field-label">Código da build do Path of Building</label>
          <div className="inscription">
            <textarea
              id="code"
              value={code}
              onChange={(e) => setCode(e.target.value)}
              placeholder="Cole aqui o código exportado pelo Path of Building (PoE2)"
              rows={compact ? 2 : 4}
              spellCheck={false}
            />
          </div>
          <div className="row">
            <button className="btn primary" onClick={() => onImportCode(code)} disabled={!code.trim() || !!importing}>
              <Glyph.Rune /> {importing === "code" ? "Lendo build…" : "Importar build"}
            </button>
          </div>
        </div>
      )}
      {error && <span className="error">{error}</span>}

      <Tutorial open={tutorialOpen} onToggle={onToggleTutorial} />
    </section>
  );
}
