/**
 * How many pages lie behind the one on screen in this window's history (React Router numbers the
 * entries), or null when it cannot be told (a router that keeps no history of the window's).
 */
export function historyIndex(): number | null {
  const index: unknown = (window.history.state as { idx?: unknown } | null)?.idx;
  return typeof index === 'number' ? index : null;
}
