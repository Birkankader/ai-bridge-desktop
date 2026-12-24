/** The most a finished thought says while its text is closed: about two lines of the column. */
const GIST_CHARS = 220;
/** How much of the end is read for it, so a very long thought costs no more than a short one. */
const GIST_SOURCE_CHARS = 2_000;
/** A thought still being written moves its start in steps this long, so its lines do not reflow at every word. */
const LIVE_STEP_CHARS = 400;

/** One line of reasoning as plain words: no heading, list, quote, emphasis or code marks. */
function plainLine(line: string): string {
  return line
    .replace(/^\s*(?:```.*$|#{1,6}\s+|>\s+|[-*+]\s+|\d+[.)]\s+)/, '')
    .replace(/\*\*|`/g, '')
    .replace(/\s+/g, ' ')
    .trim();
}

/** `text` from `start` on, at the start of a word. */
function fromWord(text: string, start: number): string {
  if (start <= 0) return text;
  const space = text.slice(start).search(/\s/);
  return space < 0 ? text.slice(start) : text.slice(start + space + 1);
}

/**
 * What a finished thought came to, in its own last sentences: a model starts by repeating the
 * request and ends with what it does next, which is what a reader following the work wants to see.
 * Nothing is rewritten; the whole thought is one click away.
 */
export function thoughtGist(thinking: string): string {
  const source = fromWord(thinking, thinking.length - GIST_SOURCE_CHARS);
  const sentences = source.split('\n').map(plainLine).filter(Boolean)
    .flatMap(line => line.split(/(?<=[.!?…])\s+/));
  let gist = '';
  for (let at = sentences.length - 1; at >= 0; at -= 1) {
    const longer = gist ? `${sentences[at]} ${gist}` : sentences[at];
    if (longer.length > GIST_CHARS) break;
    gist = longer;
  }
  if (gist || sentences.length === 0) return gist;
  const last = sentences[sentences.length - 1];
  return `${last.slice(0, GIST_CHARS).replace(/\s+\S*$/, '')}…`;
}

/** The end of a thought still being written, for a box that shows only its last lines. */
export function liveThought(thinking: string): string {
  const start = Math.floor(thinking.length / LIVE_STEP_CHARS - 1) * LIVE_STEP_CHARS;
  return fromWord(thinking, start).split('\n').map(plainLine).filter(Boolean).join('\n');
}
