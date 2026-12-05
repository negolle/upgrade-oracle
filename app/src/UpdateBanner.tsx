import { useEffect, useState } from "react";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";

/** Checks GitHub Releases for a newer signed version when the app opens. */
export function UpdateBanner() {
  const [update, setUpdate] = useState<Update | null>(null);
  const [progress, setProgress] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    check()
      .then((u) => setUpdate(u))
      .catch(() => {}); // offline or no release yet: stay quiet
  }, []);

  if (!update) return null;

  async function install() {
    if (!update) return;
    setError(null);
    let total = 0;
    let done = 0;
    try {
      await update.downloadAndInstall((e) => {
        if (e.event === "Started") total = e.data.contentLength ?? 0;
        if (e.event === "Progress") {
          done += e.data.chunkLength;
          setProgress(total ? `${Math.round((100 * done) / total)}%` : "baixando…");
        }
        if (e.event === "Finished") setProgress("instalando…");
      });
      await relaunch();
    } catch (e) {
      setProgress(null);
      setError(String(e));
    }
  }

  return (
    <div className="update-banner">
      <span>
        Nova versão {update.version} disponível{update.body ? `: ${update.body}` : ""}
      </span>
      {progress ? (
        <span className="muted">{progress}</span>
      ) : (
        <button className="btn primary small" onClick={install}>Atualizar agora</button>
      )}
      {error && <span className="error">{error}</span>}
    </div>
  );
}
