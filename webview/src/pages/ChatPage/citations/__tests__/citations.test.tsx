import { render, screen, waitFor } from '@testing-library/react';
import { renderHook } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { LoadedMessageDto } from '@/types';
import { MessageMarkdown } from '../../performance/MessageMarkdown';
import { citationsToMarkdown, linkCitations, parseCitationHref } from '../citations';
import { findSource, useWebSearchSources, WebSearchSourcesContext, type WebSearchSources } from '../WebSearchSourcesContext';

const LITERAL = '\\ue202';
const CHAR = '';

const sources: WebSearchSources = new Map([[7, {
  search: [
    { title: 'Rust 1.90 is out', url: 'https://blog.rust-lang.org/1.90', content: 'Rust 1.90 ships a new linker.' },
    { title: 'Release notes', url: 'https://www.github.com/rust-lang/rust/releases', content: 'All changes.' },
  ],
  news: [{ title: 'Rust ships', url: 'https://news.test/rust', content: 'News.' }],
}]]);

describe('web search citations', () => {
  it('turns both written forms of an anchor into a citation link and leaves code alone', () => {
    expect(linkCitations(`Out now ${LITERAL}turn7search0. Also ${CHAR}turn7news0.`))
      .toBe('Out now [1](#cite-7-search-0). Also [1](#cite-7-news-0).');
    // An upper-case marker is the same anchor.
    expect(linkCitations('A \\uE202turn7search1')).toBe('A [2](#cite-7-search-1)');
    expect(linkCitations(`Write \`${LITERAL}turn7search0\` to cite.`)).toBe(`Write \`${LITERAL}turn7search0\` to cite.`);
    expect(parseCitationHref('#cite-7-search-1')).toEqual({ turn: 7, kind: 'search', index: 1 });
    expect(parseCitationHref('#section')).toBeNull();
  });

  it('opens a group into adjacent links, keeps a highlighted span as text and drops stray markers', () => {
    expect(linkCitations(`Fast \\ue200${LITERAL}turn7search0${CHAR}turn7search1\\ue201 now.`))
      .toBe('Fast [1](#cite-7-search-0)[2](#cite-7-search-1) now.');
    expect(linkCitations('\\ue203a quoted claim\\ue204 here ')).toBe('a quoted claim here ');
    // Text with no marker comes back as the same string.
    const plain = 'No citations here.';
    expect(linkCitations(plain)).toBe(plain);
  });

  it('hides half an anchor while the reply is still streaming', () => {
    expect(linkCitations(`See ${LITERAL}turn7sea`, true)).toBe('See ');
    expect(linkCitations('See \\ue2', true)).toBe('See ');
    expect(linkCitations(`Done ${LITERAL}turn7search0`, true)).toBe('Done [1](#cite-7-search-0)');
  });

  it('copies a cited source as a Markdown link and drops an anchor that names nothing', () => {
    const source = (citation: { turn: number; kind: string; index: number }) => findSource(sources, citation);
    expect(citationsToMarkdown(`Out now${LITERAL}turn7search1. Gone${LITERAL}turn9search0.`, source))
      .toBe('Out now [github.com](https://www.github.com/rust-lang/rust/releases). Gone.');
  });

  it('draws a cited source as a chip naming its site, and nothing for an unknown anchor', async () => {
    const view = render(
      <WebSearchSourcesContext.Provider value={sources}>
        <MessageMarkdown
          content={`Rust 1.90 is out${LITERAL}turn7search0 and noted${LITERAL}turn7news0 but not${LITERAL}turn3search0.`}
          isStreaming={false}
          workingDirectory={null}
        />
      </WebSearchSourcesContext.Provider>,
    );
    const chip = await screen.findByRole('link', { name: 'Rust 1.90 is out (blog.rust-lang.org)' });
    expect(chip).toHaveAttribute('href', 'https://blog.rust-lang.org/1.90');
    expect(chip.textContent).toBe('blog.rust-lang.org');
    expect(screen.getByRole('link', { name: 'Rust ships (news.test)' })).toHaveAttribute('href', 'https://news.test/rust');
    await waitFor(() => expect(view.container.querySelectorAll('[data-citation]')).toHaveLength(2));
    expect(view.container.textContent).not.toContain('ue202');
    expect(view.container.textContent).not.toContain('turn3');
  });

  it('maps every finished search of the transcript by its turn and keeps the map while it is the same', () => {
    const search = (turn: number, uuid: string) => ({
      uuid, type: 'assistant', nativeTool: {
        toolCallId: uuid, name: 'web_search', status: 'done', arguments: { query: 'q' },
        result: { turn, results: [{ title: 'A', url: 'https://a.test', content: 'a' }, { url: 'javascript:alert(1)' }], newsResults: [] },
      },
    }) as unknown as LoadedMessageDto;
    const first = [search(7, 'a')];
    const { result, rerender } = renderHook(({ messages }) => useWebSearchSources(messages), { initialProps: { messages: first } });
    const map = result.current;
    // Only an http(s) page becomes a source.
    expect(map.get(7)?.search).toHaveLength(1);
    rerender({ messages: [...first, { uuid: 'text', type: 'assistant' } as unknown as LoadedMessageDto] });
    expect(result.current).toBe(map);
    rerender({ messages: [...first, search(9, 'b')] });
    expect(result.current).not.toBe(map);
    expect([...result.current.keys()]).toEqual([7, 9]);
  });
});
