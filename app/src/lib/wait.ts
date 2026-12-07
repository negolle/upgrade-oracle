// Texto da espera pelo limite do trade da GGG (vale por IP, com ou sem login).

/** Segundos em "m:ss" (520 -> "8:40"). */
export function fmtCountdown(seconds: number): string {
  const s = Math.max(0, Math.ceil(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export function waitMessage(seconds: number): string {
  return `Limite do trade da GGG atingido (vale para o seu IP, com ou sem login). Volta em ${fmtCountdown(seconds)}.`;
}

export const WAIT_HINT = "Usar o site de trade no navegador ao mesmo tempo gasta o mesmo limite.";
