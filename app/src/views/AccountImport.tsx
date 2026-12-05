import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { AccountState, CharacterInfo } from "../lib/types";
import { Glyph } from "../ui/icons";

/**
 * Pick a character from the player's Path of Exile account, the way Path of Building
 * imports one: GGG's own login page in the browser, then the account's character list.
 */
export function AccountImport({
  account,
  setAccount,
  importing,
  onImport,
  onUseCode,
}: {
  account: AccountState | null;
  setAccount: (a: AccountState) => void;
  importing: string | null;
  onImport: (name: string) => void;
  onUseCode: () => void;
}) {
  const [waitingLogin, setWaitingLogin] = useState(false);
  const [chars, setChars] = useState<CharacterInfo[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [league, setLeague] = useState<string>("");

  const loggedIn = !!account?.loggedIn;

  async function loadCharacters() {
    setLoading(true);
    setError(null);
    try {
      const list = await invoke<CharacterInfo[]>("account_characters");
      setChars(list);
      setLeague((cur) => (cur && list.some((c) => c.league === cur) ? cur : list[0]?.league ?? ""));
    } catch (e) {
      setError(String(e));
      // An expired login is forgotten on the Rust side; show the login button again.
      invoke<AccountState>("account_status").then(setAccount).catch(() => {});
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    if (loggedIn && chars === null) loadCharacters();
    if (!loggedIn) setChars(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loggedIn]);

  async function login() {
    setWaitingLogin(true);
    setError(null);
    try {
      setAccount(await invoke<AccountState>("account_login"));
    } catch (e) {
      setError(String(e));
    } finally {
      setWaitingLogin(false);
    }
  }

  async function logout() {
    setAccount(await invoke<AccountState>("account_logout"));
    setChars(null);
  }

  const leagues = useMemo(() => {
    const seen: string[] = [];
    for (const c of chars ?? []) if (!seen.includes(c.league)) seen.push(c.league);
    return seen;
  }, [chars]);
  const shown = (chars ?? []).filter((c) => !league || c.league === league);

  if (!account) return null;

  if (!account.available) {
    return (
      <div className="acct-pending">
        <div className="acct-pending-seal"><Glyph.Hourglass /></div>
        <div>
          <b>Entrar com a conta do Path of Exile: aguardando aprovação da GGG</b>
          <p className="muted small">
            O app vai usar o login oficial da GGG, o mesmo tipo que o Path of Building usa: você entra na página da GGG,
            escolhe o personagem e o Oráculo importa equipamento, árvore e gemas sem precisar de código. A GGG ainda não
            liberou o acesso para o app; quando liberar, este botão passa a funcionar numa atualização automática.
          </p>
          <button className="btn quiet small" onClick={onUseCode}><Glyph.Scroll /> Colar o código da build</button>
        </div>
      </div>
    );
  }

  if (!loggedIn) {
    return (
      <div className="acct-login">
        <button className="btn primary" onClick={login} disabled={waitingLogin}>
          <Glyph.Key /> {waitingLogin ? "Aguardando o login no navegador…" : "Entrar com a conta do Path of Exile"}
        </button>
        <p className="muted small">
          {waitingLogin
            ? "Termine o login na página da GGG que abriu no navegador e autorize o Upgrade Oracle. Depois é só voltar aqui."
            : "Abre a página oficial da GGG no seu navegador. A senha fica só lá; o app recebe apenas a permissão de ver os seus personagens."}
        </p>
        {error && <span className="error">{error}</span>}
      </div>
    );
  }

  return (
    <div className="acct">
      <div className="acct-head">
        <span className="acct-who">
          <span className="dot" /> Conta <b>{account.account}</b>
        </span>
        {leagues.length > 1 && (
          <select value={league} onChange={(e) => setLeague(e.target.value)} aria-label="Liga">
            {leagues.map((l) => <option key={l}>{l}</option>)}
          </select>
        )}
        <span className="spacer" />
        <button className="link" onClick={loadCharacters} disabled={loading || !!importing}>Atualizar lista</button>
        <button className="link" onClick={logout} disabled={!!importing}>Sair</button>
      </div>
      {loading && !chars && <p className="muted small"><span className="pulse-dot" /> Buscando os seus personagens…</p>}
      {chars && chars.length === 0 && <p className="muted small">Nenhum personagem de Path of Exile 2 nesta conta.</p>}
      {shown.length > 0 && (
        <ul className="char-list">
          {shown.map((c) => (
            <li key={c.name}>
              <button
                className={`char-row ${importing === c.name ? "busy" : ""}`}
                disabled={!!importing}
                onClick={() => onImport(c.name)}
              >
                <span className="char-lvl">{c.level}</span>
                <span className="char-id">
                  <b>{c.name}</b>
                  <span className="muted">{c.class}{c.expired ? " · liga encerrada" : ""}</span>
                </span>
                {c.current && <span className="char-tag">jogando agora</span>}
                <span className="char-go">
                  {importing === c.name ? <><span className="pulse-dot" /> Importando…</> : <><Glyph.Rune /> Importar</>}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {error && <span className="error">{error}</span>}
    </div>
  );
}
