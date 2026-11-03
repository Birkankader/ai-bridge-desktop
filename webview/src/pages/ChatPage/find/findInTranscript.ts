/**
 * Find in chat works on the text the transcript has drawn, so a match is what the
 * reader can see, and a code block's tokens count as one run of text.
 *
 * It reads the document rather than the messages: what a row draws (Markdown,
 * a tool card's summary, a folded group) is decided by its renderer, and nothing
 * else in the app knows it. A closed step group and a folded section stay in the
 * document, so they are searched and opened when a match in them is reached. A tool
 * card that has not been opened has no body in the document, and is not searched.
 */

/** More than anyone walks through, and the most a highlight is asked to paint. */
export const MAX_FIND_MATCHES = 2000;

/** A surface of its own, or text that is not part of what the chat says. */
const NOT_CHAT_TEXT = 'button, [aria-hidden="true"], .sr-only, svg, style, script, [data-prompt-dock]';

/** Text in two of these does not read as one run, even with no markup between it. */
const BLOCK_TAGS = new Set([
  'P', 'DIV', 'LI', 'UL', 'OL', 'PRE', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'TR', 'TD', 'TH', 'TABLE', 'BLOCKQUOTE',
  'SUMMARY', 'DETAILS', 'SECTION', 'ARTICLE',
]);

/**
 * Case folding that keeps every character's position, and that a Turkish reader can
 * rely on: `i`, `I`, `İ` and `ı` find each other. `İ` is the one character that
 * lower-cases to two, so it goes first; nothing else changes length.
 */
export function foldForFind(text: string): string {
  return text.replace(/[İı]/g, 'i').toLowerCase();
}

function blockOf(node: Node, root: Element): Node {
  let element = node.parentElement;
  while (element && element !== root) {
    if (BLOCK_TAGS.has(element.tagName)) return element;
    element = element.parentElement;
  }
  return root;
}

interface Run {
  nodes: Text[];
  /** Where each node starts in `text`. */
  starts: number[];
  text: string;
}

function collectRuns(root: Element): Run[] {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, {
    acceptNode(node) {
      if (node.nodeType === Node.ELEMENT_NODE) {
        return (node as Element).matches(NOT_CHAT_TEXT) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_SKIP;
      }
      return NodeFilter.FILTER_ACCEPT;
    },
  });
  const runs: Run[] = [];
  let run: Run | null = null;
  let block: Node | null = null;
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const text = node as Text;
    if (!text.data) continue;
    const owner = blockOf(text, root);
    if (!run || owner !== block) {
      run = { nodes: [], starts: [], text: '' };
      runs.push(run);
      block = owner;
    }
    run.nodes.push(text);
    run.starts.push(run.text.length);
    run.text += text.data;
  }
  return runs;
}

function nodeAt(run: Run, offset: number): number {
  let low = 0;
  let high = run.starts.length - 1;
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if (run.starts[middle] <= offset) low = middle;
    else high = middle - 1;
  }
  return low;
}

export interface FindResult {
  ranges: Range[];
  /** More matches exist than `ranges` holds. */
  truncated: boolean;
}

/** Every match of `query` under `root`, in document order. */
export function findInTranscript(root: Element, query: string): FindResult {
  const needle = foldForFind(query);
  const ranges: Range[] = [];
  if (!needle) return { ranges, truncated: false };
  for (const run of collectRuns(root)) {
    const haystack = foldForFind(run.text);
    for (let at = haystack.indexOf(needle); at !== -1; at = haystack.indexOf(needle, at + needle.length)) {
      if (ranges.length === MAX_FIND_MATCHES) return { ranges, truncated: true };
      const first = nodeAt(run, at);
      const last = nodeAt(run, at + needle.length - 1);
      const range = document.createRange();
      range.setStart(run.nodes[first], at - run.starts[first]);
      range.setEnd(run.nodes[last], at + needle.length - run.starts[last]);
      ranges.push(range);
    }
  }
  return { ranges, truncated: false };
}

/**
 * The match to start on: the first at or after the reader's place, so opening find
 * does not throw them to the top of a long chat. Compared in document order, which
 * also holds for a match with no box (a closed group, a folded section).
 */
export function firstMatchFrom(ranges: Range[], place: Node | null): number {
  if (!place || ranges.length === 0) return 0;
  let low = 0;
  let high = ranges.length;
  while (low < high) {
    const middle = Math.floor((low + high) / 2);
    let before: boolean;
    try {
      before = ranges[middle].comparePoint(place, 0) > 0;
    } catch {
      return 0;
    }
    if (before) low = middle + 1;
    else high = middle;
  }
  return low === ranges.length ? 0 : low;
}

/** Asks whatever hides a match to show it: a closed step group, a folded section. */
export const CHAT_FIND_REVEAL_EVENT = 'chat-find-reveal';

/** Opens what hides the match and brings it to the middle of the transcript. */
export function revealMatch(range: Range): () => void {
  const element = range.startContainer.parentElement;
  if (!element) return () => {};
  element.dispatchEvent(new CustomEvent(CHAT_FIND_REVEAL_EVENT, { bubbles: true }));
  // Two frames: React opens the group and rows around the match wake to their real
  // height, which moves the match off the spot the first scroll put it on.
  const place = () => {
    if (element.isConnected) element.scrollIntoView({ block: 'center', behavior: 'auto' });
  };
  let frame = requestAnimationFrame(() => {
    place();
    frame = requestAnimationFrame(place);
  });
  return () => cancelAnimationFrame(frame);
}

const ALL_MATCHES = 'chat-find';
const ACTIVE_MATCH = 'chat-find-active';

/**
 * Paints through the CSS Custom Highlight API, which needs no element around the
 * text: wrapping matches in marks would rewrite the DOM React owns. Where the API is
 * missing (older WebKit) nothing is painted; the count and the scroll still work.
 */
export function paintMatches(ranges: Range[], active: number): void {
  if (typeof CSS === 'undefined' || !CSS.highlights || typeof Highlight === 'undefined') return;
  const current = ranges[active];
  CSS.highlights.set(ALL_MATCHES, new Highlight(...ranges.filter(range => range !== current)));
  if (current) CSS.highlights.set(ACTIVE_MATCH, new Highlight(current));
  else CSS.highlights.delete(ACTIVE_MATCH);
}

export function clearMatches(): void {
  if (typeof CSS === 'undefined' || !CSS.highlights) return;
  CSS.highlights.delete(ALL_MATCHES);
  CSS.highlights.delete(ACTIVE_MATCH);
}
