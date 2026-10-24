// webview/src/api/bridge/reconnectBackoff.ts

export const RECONNECT_INITIAL_DELAY_MS = 1_000;
export const RECONNECT_MAX_DELAY_MS = 15_000;
export const RECONNECT_JITTER_RATIO = 0.2;

/**
 * Delay before reconnect attempt `attempt` (1-based): doubling from 1 s, +/-20 % jitter, never above 15 s.
 *
 * The jitter spreads out the retries of several panels that share one backend, so they do
 * not all hit it in the same instant when it comes back. The final clamp keeps "15 s cap"
 * true even when the jitter would push the capped delay above it.
 */
export function reconnectDelayMs(attempt: number, random: () => number = Math.random): number {
  const n = Math.max(1, Math.floor(attempt));
  const base = Math.min(RECONNECT_MAX_DELAY_MS, RECONNECT_INITIAL_DELAY_MS * 2 ** (n - 1));
  const factor = 1 - RECONNECT_JITTER_RATIO + 2 * RECONNECT_JITTER_RATIO * random();
  return Math.min(RECONNECT_MAX_DELAY_MS, Math.round(base * factor));
}
