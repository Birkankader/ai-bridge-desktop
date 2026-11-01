/**
 * Adds text to the end of the composer draft and puts the caret after it.
 *
 * Fired by callers that sit outside the composer's tree — the context menu's
 * "Quote selection" and the palette's quick requests. Appending, never
 * replacing, so whatever the user had already typed survives.
 */
export const INSERT_INTO_COMPOSER_EVENT = 'composer:insert-text';

export interface InsertIntoComposerDetail {
  text: string;
}

export function insertIntoComposer(text: string): void {
  window.dispatchEvent(new CustomEvent<InsertIntoComposerDetail>(INSERT_INTO_COMPOSER_EVENT, { detail: { text } }));
}

/**
 * Replaces the composer draft and puts the caret at its end, instead of appending. Used to complete
 * a picked `/command` to `/<name> ` so the user can type its argument. The composer re-runs its `/`
 * detection afterwards, so the next Enter still goes through the command's expansion rather than
 * sending the literal text.
 */
export const SET_COMPOSER_DRAFT_EVENT = 'composer:set-draft';

export interface SetComposerDraftDetail {
  text: string;
}

export function setComposerDraft(text: string): void {
  window.dispatchEvent(new CustomEvent<SetComposerDraftDetail>(SET_COMPOSER_DRAFT_EVENT, { detail: { text } }));
}

/** The draft with [text] added after it, separated by a blank line. */
export function appendToDraft(draft: string, text: string): string {
  return draft.trim() ? draft + '\n\n' + text : text;
}

/** [text] as a Markdown quote, followed by an empty line to write the reply on. */
export function quoteForReply(text: string): string {
  const lines = text.replace(/\s+$/, '').split('\n');
  return lines.map(line => (line ? '> ' + line : '>')).join('\n') + '\n\n';
}
