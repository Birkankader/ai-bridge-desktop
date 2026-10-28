/**
 * The `@path` mention as the Claude Code CLI reads it, and as the composer types it.
 *
 * The CLI ends an `@` token at whitespace, so a path with a space in it (a Windows user
 * name, `Documents\My Projects`, a folder called `personel website`) would be cut short
 * and the file never attached. It reads `@"<path>"` as one token: its quoted form is the
 * regular expression `(^|\s)@"([^"]+)"`, and an unquoted token that starts with a quote is
 * ignored. So a mention is written quoted exactly when the path has whitespace, and the
 * composer has to read both forms: typing, highlighting, and the chips of a sent message.
 */

/** Whether `@<path>` must be quoted for the CLI to read it as one token. */
export function mentionNeedsQuotes(path: string): boolean {
  // A path with a quote in it cannot be quoted; the CLI could not read either spelling.
  return /\s/.test(path) && !path.includes('"');
}

/** `@path`, or `@"path"` when the path has whitespace. The one place a mention is spelled. */
export function formatMention(path: string): string {
  return mentionNeedsQuotes(path) ? `@"${path}"` : `@${path}`;
}

/** The path inside a mention token: no `@`, and no quotes around a quoted one. */
export function unquoteMention(token: string): string {
  const body = token.startsWith('@') ? token.slice(1) : token;
  return body.length >= 2 && body.startsWith('"') && body.endsWith('"') ? body.slice(1, -1) : body;
}

/** The mention the caret is in, as the composer sees it while the user types. */
export interface MentionAtCaret {
  /** Offset of the `@`. */
  start: number;
  /** What is typed after the `@`, quote included: the span a chosen result replaces. */
  typed: string;
  /** What to search for: `typed` without the opening quote. */
  query: string;
  /** The user opened a quote (`@"`), so whitespace belongs to the query. */
  quoted: boolean;
}

/**
 * The mention the caret sits in, or null.
 *
 * An `@` starts one only at the start of a line or after a space, so an email address never
 * does. An unquoted query ends at the first whitespace. After `@"` the query runs to the
 * closing quote, spaces included, and ends there or at the end of the line.
 *
 * `isCaretInMentionToken` and `useMention.detectMention` both read the caret through this, so
 * the slash-command panel and the mention menu agree about who owns the slot above the
 * composer.
 */
export function findMentionAtCaret(value: string, caretPosition: number): MentionAtCaret | null {
  const textBeforeCaret = value.slice(0, caretPosition);

  const start = textBeforeCaret.lastIndexOf('@');
  if (start === -1) return null;

  const charBeforeAt = start > 0 ? value[start - 1] : null;
  const isValidTrigger = charBeforeAt === null || charBeforeAt === ' ' || charBeforeAt === '\n';
  if (!isValidTrigger) return null;

  const typed = textBeforeCaret.slice(start + 1);
  if (typed.startsWith('"')) {
    const query = typed.slice(1);
    // The quote was closed, or the line ended: the mention is settled.
    if (/["\n]/.test(query)) return null;
    return { start, typed, query, quoted: true };
  }
  if (/\s/.test(typed)) return null;
  return { start, typed, query: typed, quoted: false };
}
