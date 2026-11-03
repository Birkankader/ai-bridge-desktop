import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  CHAT_FIND_REVEAL_EVENT,
  MAX_FIND_MATCHES,
  clearMatches,
  findInTranscript,
  firstMatchFrom,
  foldForFind,
  paintMatches,
  revealMatch,
} from '../findInTranscript';

function transcript(html: string): HTMLElement {
  const root = document.createElement('div');
  root.innerHTML = html;
  document.body.append(root);
  return root;
}

afterEach(() => {
  document.body.innerHTML = '';
  vi.unstubAllGlobals();
});

describe('foldForFind', () => {
  it('lets the Turkish i forms find each other and keeps every position', () => {
    expect(foldForFind('İstanbul')).toBe(foldForFind('istanbul'));
    expect(foldForFind('KIŞ')).toBe(foldForFind('kiş'.replace('i', 'ı')).replace('ı', 'i'));
    for (const text of ['İİ', 'aİb', 'ıI', 'Straße']) {
      expect(foldForFind(text)).toHaveLength(text.length);
    }
  });
});

describe('findInTranscript', () => {
  it('matches case-insensitively and in document order', () => {
    const root = transcript('<p>Error here</p><p>an error and an ERROR</p>');
    const { ranges, truncated } = findInTranscript(root, 'error');
    expect(ranges.map(range => range.toString())).toEqual(['Error', 'error', 'ERROR']);
    expect(truncated).toBe(false);
  });

  it('finds a word split over spans, as a highlighted code block draws it', () => {
    const root = transcript('<pre><code><span>con</span><span>st</span> x</code></pre>');
    const [range] = findInTranscript(root, 'const x').ranges;
    expect(range.toString()).toBe('const x');
  });

  it('does not join the text of two blocks into a match', () => {
    const root = transcript('<p>foo</p><p>bar</p>');
    expect(findInTranscript(root, 'foobar').ranges).toEqual([]);
  });

  it('skips what is not the chat\'s text', () => {
    const root = transcript(`
      <button>needle</button>
      <span aria-hidden="true">needle</span>
      <span class="sr-only">needle</span>
      <div data-prompt-dock>needle</div>
      <p>needle</p>`);
    expect(findInTranscript(root, 'needle').ranges).toHaveLength(1);
  });

  it('searches a closed step group, which stays in the document', () => {
    const root = transcript('<details><summary>Steps</summary><div>inside the group</div></details>');
    expect(findInTranscript(root, 'inside').ranges).toHaveLength(1);
  });

  it('an empty query finds nothing', () => {
    expect(findInTranscript(transcript('<p>text</p>'), '').ranges).toEqual([]);
  });

  it('stops at the limit and says there are more', () => {
    const root = transcript(`<p>${'x '.repeat(MAX_FIND_MATCHES + 5)}</p>`);
    const { ranges, truncated } = findInTranscript(root, 'x');
    expect(ranges).toHaveLength(MAX_FIND_MATCHES);
    expect(truncated).toBe(true);
  });
});

describe('firstMatchFrom', () => {
  it('starts at the first match at or after the reader\'s place', () => {
    const root = transcript('<p>a one</p><p id="place">two</p><p>a three</p><p>a four</p>');
    const { ranges } = findInTranscript(root, 'a ');
    expect(firstMatchFrom(ranges, root.querySelector('#place'))).toBe(1);
  });

  it('wraps to the top past the last match, and starts there with no place', () => {
    const root = transcript('<p>a one</p><p id="place">two</p>');
    const { ranges } = findInTranscript(root, 'a ');
    expect(firstMatchFrom(ranges, root.querySelector('#place'))).toBe(0);
    expect(firstMatchFrom(ranges, null)).toBe(0);
  });
});

describe('revealMatch', () => {
  it('asks what hides the match to show it, then brings it into view', async () => {
    const root = transcript('<section><p>needle</p></section>');
    const scroll = vi.fn();
    root.querySelector('p')!.scrollIntoView = scroll;
    const reveal = vi.fn();
    root.addEventListener(CHAT_FIND_REVEAL_EVENT, reveal);
    const frames: FrameRequestCallback[] = [];
    vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => frames.push(callback));
    vi.stubGlobal('cancelAnimationFrame', () => {});

    revealMatch(findInTranscript(root, 'needle').ranges[0]);
    expect(reveal).toHaveBeenCalledTimes(1);
    expect(scroll).not.toHaveBeenCalled();
    frames.shift()!(0);
    frames.shift()!(0);
    expect(scroll).toHaveBeenCalledTimes(2);
    expect(scroll).toHaveBeenCalledWith({ block: 'center', behavior: 'auto' });
  });
});

describe('painting', () => {
  it('paints the current match apart from the rest and clears both', () => {
    class FakeHighlight {
      ranges: Range[];
      constructor(...ranges: Range[]) {
        this.ranges = ranges;
      }
    }
    const highlights = new Map<string, FakeHighlight>();
    vi.stubGlobal('Highlight', FakeHighlight);
    vi.stubGlobal('CSS', { highlights });
    const { ranges } = findInTranscript(transcript('<p>a a a</p>'), 'a');

    paintMatches(ranges, 1);
    expect(highlights.get('chat-find')!.ranges).toEqual([ranges[0], ranges[2]]);
    expect(highlights.get('chat-find-active')!.ranges).toEqual([ranges[1]]);

    clearMatches();
    expect(highlights.size).toBe(0);
  });

  it('does nothing where the highlight API is missing', () => {
    vi.stubGlobal('CSS', {});
    expect(() => paintMatches(findInTranscript(transcript('<p>a</p>'), 'a').ranges, 0)).not.toThrow();
    expect(() => clearMatches()).not.toThrow();
  });
});
