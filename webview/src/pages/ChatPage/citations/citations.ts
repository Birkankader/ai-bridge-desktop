/**
 * Web search citations as the built-in agent writes them, in LibreChat's anchor format.
 *
 * The web_search tool labels every source `turn{T}search{i}` (or `news{i}`), where T is the
 * search's own turn number and i its index. The model cites a source by writing that anchor; it may
 * group several between `` and `` and mark a quoted span between `` and ``.
 * Models write the six characters `` as often as the private-use character itself, so both
 * forms are read. Nothing here trusts the anchor: a turn or index that names no search result is
 * dropped, never guessed.
 */

/** The kinds LibreChat defines; this app's search only produces `search` and `news`. */
const KINDS = 'search|image|news|video|ref|file';
/** One marker, `\ue2xx` written out (any case of the `e`) or the private-use character itself. */
const mark = (digits: string) => `(?:\\\\u[eE]${digits}|\\ue${digits})`;
const STANDALONE = new RegExp(`${mark('202')}turn(\\d+)(${KINDS})(\\d+)`, 'g');
const COMPOSITE = new RegExp(`${mark('200')}([\\s\\S]*?)${mark('201')}`, 'g');
const SPAN = new RegExp(`${mark('203')}([\\s\\S]*?)${mark('204')}`, 'g');
const STRAY = new RegExp(`\\\\u[eE]20[0-6]|[\\ue200-\\ue206]`, 'g');
/** The end of a reply still streaming: half an anchor, or half of its marker. */
const PARTIAL = new RegExp(`(?:${mark('202')}[a-z0-9]*|\\\\(?:u(?:[eE](?:2(?:0[0-6]?)?)?)?)?)$`);
const CODE = /```[\s\S]*?```|~~~[\s\S]*?~~~|`+[^`\n]*?`+/g;
const CITE_HREF = /^#cite-(\d+)-([a-z]+)-(\d+)$/;

export interface Citation { turn: number; kind: string; index: number }

/** The href a citation link carries through the Markdown renderer. */
export const citationHref = ({ turn, kind, index }: Citation) => `#cite-${turn}-${kind}-${index}`;

export function parseCitationHref(href: string): Citation | null {
  const match = CITE_HREF.exec(href);
  return match ? { turn: Number(match[1]), kind: match[2], index: Number(match[3]) } : null;
}

/** Whether the text holds any marker at all; most replies do not, and skip the work. */
export function hasCitationMarkers(text: string): boolean {
  return /\\u[eE]20[0-6]|[-]/.test(text);
}

/**
 * Rewrite the text outside code with `replace` applied to each anchor, groups and spans resolved,
 * and every stray marker removed. Code keeps what the model wrote.
 */
function rewrite(text: string, replace: (citation: Citation) => string, streaming: boolean): string {
  if (!hasCitationMarkers(text) && !(streaming && PARTIAL.test(text))) return text;
  // NUL marks the code set aside here; reply text never contains it.
  const code: string[] = [];
  let out = text.replace(CODE, (span) => `\u0000${code.push(span) - 1}\u0000`);
  const cite = (turn: string, kind: string, index: string) => replace({ turn: Number(turn), kind, index: Number(index) });
  out = out.replace(COMPOSITE, (_, inner: string) =>
    [...inner.matchAll(STANDALONE)].map(([, turn, kind, index]) => cite(turn, kind, index)).join(''));
  out = out.replace(STANDALONE, (_, turn: string, kind: string, index: string) => cite(turn, kind, index));
  out = out.replace(SPAN, (_, inner: string) => inner);
  if (streaming) out = out.replace(PARTIAL, '');
  out = out.replace(STRAY, '');
  // eslint-disable-next-line no-control-regex -- the NUL markers set above
  return out.replace(/\u0000(\d+)\u0000/g, (_, index) => code[Number(index)]);
}

/**
 * Turn every anchor into a Markdown link with a `#cite-` href, which the message renderer draws as
 * a source chip. The link text is the source's number, for any renderer that draws it as a link.
 */
export function linkCitations(text: string, streaming = false): string {
  return rewrite(text, (citation) => `[${citation.index + 1}](${citationHref(citation)})`, streaming);
}

export interface CitedSource { title: string; url: string }

/**
 * The reply as plain Markdown for copying: each anchor that names a known source becomes a link to
 * it, and the rest of the markers go.
 */
export function citationsToMarkdown(text: string, source: (citation: Citation) => CitedSource | null): string {
  return rewrite(text, (citation) => {
    const found = source(citation);
    if (!found) return '';
    return ` [${sourceHost(found.url).replace(/[[\]]/g, '')}](${found.url})`;
  }, false);
}

/** A source's site as a chip names it: the host without `www.`. */
export function sourceHost(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, '') || url;
  } catch {
    return url;
  }
}
