/** Someone the office's chat can tag: their login and the name the room shows. */
export interface Taggable {
  id: string;
  name: string;
}

/** What the user is typing after an `@`: where the `@` is, and the text between it and the caret. */
export interface MentionQuery {
  at: number;
  query: string;
}

/** A piece of a line: plain text, or an `@name` of someone in the office. */
export interface LinePart {
  text: string;
  tag?: 'me' | 'other';
}

/** The most names offered at once. */
export const SUGGESTIONS_MAX = 6;
/** The longest text after an `@` that is still looked up. */
const QUERY_MAX = 48;
const WORD = /[\p{L}\p{N}]/u;

/** Lower case with the Turkish i's as one letter, as the core compares names (`office/chat.rs`). */
function fold(text: string): string {
  return text.toLowerCase().replace(/\u0307/g, '').replace(/\u0131/g, 'i');
}

function firstWord(name: string): string {
  return name.trim().split(/\s+/)[0] ?? '';
}

/**
 * The name the user is typing at `caret`: after an `@` that starts a word, up to the caret, on one
 * line; null when they are not typing one. A space at the end ends the name.
 */
export function mentionQuery(text: string, caret: number): MentionQuery | null {
  const before = text.slice(0, caret);
  const at = before.lastIndexOf('@');
  if (at < 0 || (at > 0 && WORD.test(before[at - 1]))) return null;
  const query = before.slice(at + 1);
  if (query.length > QUERY_MAX || /^\s|\s$/.test(query)) return null;
  return { at, query };
}

/**
 * The people of `people` whose name, a word of it, or login starts with `query`, in the order given,
 * the ones whose whole name starts with it first.
 */
export function suggestPeople<T extends Taggable>(people: readonly T[], query: string): T[] {
  const wanted = fold(query);
  const starts = people.filter(person => fold(person.name).startsWith(wanted));
  const within = people.filter(person => !starts.includes(person)
    && [person.id, ...person.name.split(/\s+/)].some(word => fold(word).startsWith(wanted)));
  return [...starts, ...within].slice(0, SUGGESTIONS_MAX);
}

/** `text` with what was typed after the `@` replaced by `name` and a space, and where the caret goes. */
export function insertMention(text: string, { at, query }: MentionQuery, name: string): { text: string; caret: number } {
  const rest = text.slice(at + 1 + query.length);
  const head = `${text.slice(0, at)}@${name}`;
  return { text: `${head}${rest.startsWith(' ') ? '' : ' '}${rest}`, caret: head.length + 1 };
}

/**
 * `text` cut into plain text and the `@name`s of `people` in it: a login, a display name or its first
 * word, with no letter or digit after it, the longest that fits. A first word that is also the user's
 * (`me`) tags the user, as the core counts it.
 */
export function lineParts(text: string, people: readonly Taggable[], me: string | null): LinePart[] {
  const names = people.flatMap(person => [person.id, person.name.trim(), firstWord(person.name)]
    .filter(Boolean)
    .map(name => ({ name: fold(name), length: name.length, mine: person.id === me })));
  const parts: LinePart[] = [];
  let from = 0;
  for (let at = text.indexOf('@'); at >= 0; at = text.indexOf('@', at + 1)) {
    if (at < from) continue;
    let best: { length: number; mine: boolean } | null = null;
    for (const { name, length, mine } of names) {
      const end = at + 1 + length;
      if (fold(text.slice(at + 1, end)) !== name || WORD.test(text[end] ?? '')) continue;
      if (!best || length > best.length || (length === best.length && mine)) best = { length, mine };
    }
    if (!best) continue;
    const end = at + 1 + best.length;
    if (at > from) parts.push({ text: text.slice(from, at) });
    parts.push({ text: text.slice(at, end), tag: best.mine ? 'me' : 'other' });
    from = end;
  }
  if (from < text.length) parts.push({ text: text.slice(from) });
  return parts;
}
