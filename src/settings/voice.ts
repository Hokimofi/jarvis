/** Limiar sugerido a partir do maior escore medido falando a frase: um pouco abaixo do que
 * a voz da pessoa alcançou, sem descer a ponto de disparar com qualquer conversa. */
export function suggestThreshold(peak: number): number | null {
  if (!Number.isFinite(peak) || peak < 0.15) return null;
  return Math.round(Math.min(0.8, Math.max(0.1, peak * 0.6)) * 100) / 100;
}
