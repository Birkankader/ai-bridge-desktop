/**
 * [text] put into [draft] at [caret], with one space on a side where it would otherwise run into a
 * word, and the caret after it. Nothing already typed is replaced.
 */
export function spliceDictated(draft: string, caret: number, text: string): { value: string; caret: number } {
  const at = Math.max(0, Math.min(caret, draft.length));
  const before = draft.slice(0, at);
  const after = draft.slice(at);
  const lead = before !== '' && !/\s$/.test(before) ? ' ' : '';
  const trail = after !== '' && !/^[\s.,;:!?)\]}]/.test(after) ? ' ' : '';
  const inserted = lead + text + trail;
  return { value: before + inserted + after, caret: before.length + lead.length + text.length };
}
