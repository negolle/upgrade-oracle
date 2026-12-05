// Formatting of prices in exalts and divines, shared by the item panel and the upgrade list.

const num = (v: number) =>
  v.toLocaleString("pt-BR", { maximumFractionDigits: v < 10 ? 1 : 0, minimumFractionDigits: 0 });

/** "24 ex", "1,2 div". Prices of a divine or more are shown in divines. */
export function fmtPrice(ex: number | null | undefined, divineInExalted?: number | null): string {
  if (ex == null) return "–";
  if (divineInExalted && ex >= divineInExalted * 0.95) return `${num(ex / divineInExalted)} div`;
  if (ex > 0 && ex < 0.1) return "<0,1 ex";
  return `${num(ex)} ex`;
}

/** "há 12 min", "há 3 h": how old the poe.ninja prices are. */
export function ago(unixSeconds: number | null | undefined): string {
  if (!unixSeconds) return "";
  const s = Math.max(0, Date.now() / 1000 - unixSeconds);
  if (s < 90) return "agora";
  if (s < 3600) return `há ${Math.round(s / 60)} min`;
  if (s < 48 * 3600) return `há ${Math.round(s / 3600)} h`;
  return `há ${Math.round(s / 86400)} dias`;
}

export const SOURCE_LABEL: Record<string, string> = {
  "poe.ninja": "poe.ninja",
  "poe.ninja direto": "poe.ninja",
  cache: "poe.ninja (guardado)",
  trade: "trade",
  tabela: "tabela aproximada",
};
