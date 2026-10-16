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

/** The draft with [text] added after it, separated by a blank line. */
export function appendToDraft(draft: string, text: string): string {
  return draft.trim() ? draft + '\n\n' + text : text;
}

/** [text] as a Markdown quote, followed by an empty line to write the reply on. */
export function quoteForReply(text: string): string {
  const lines = text.replace(/\s+$/, '').split('\n');
  return lines.map(line => (line ? '> ' + line : '>')).join('\n') + '\n\n';
}
