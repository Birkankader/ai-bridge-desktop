export function calculateContextWindowPercent(
  totalTokens: number,
  contextWindow: number,
  _maxOutputTokens: number,
): number {
  if (!Number.isFinite(contextWindow) || contextWindow <= 0 || !Number.isFinite(totalTokens)) return 0;
  // Match Claude Code's status line: latest input (including cached/system
  // tokens) divided by the full window. Output reserves are not consumed input.
  const percent = Math.round((totalTokens / contextWindow) * 100);
  return Math.max(0, Math.min(percent, 100));
}
