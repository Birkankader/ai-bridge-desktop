import { createContext, useContext, useMemo, useRef } from 'react';
import type { LoadedMessageDto } from '@/types';
import type { Citation } from './citations';

/** One source as the web_search tool returned it (`results` and `newsResults` entries). */
export interface WebSearchSource {
  title: string;
  url: string;
  content: string;
  published?: string | null;
  attribution?: string;
  read?: boolean;
}

/** The chat's searches by their turn number: what an anchor `turn{T}` points into. */
export type WebSearchSources = ReadonlyMap<number, { search: WebSearchSource[]; news: WebSearchSource[] }>;

const EMPTY: WebSearchSources = new Map();

/**
 * The searches of the transcript on screen, for the citation chips inside its replies. A context
 * because the chip sits inside memoised Markdown, several layers below the message list.
 */
export const WebSearchSourcesContext = createContext<WebSearchSources>(EMPTY);

export function useWebSearchSource(citation: Citation): WebSearchSource | null {
  const sources = useContext(WebSearchSourcesContext);
  return findSource(sources, citation);
}

export function findSource(sources: WebSearchSources, { turn, kind, index }: Citation): WebSearchSource | null {
  const search = sources.get(turn);
  if (!search) return null;
  const list = kind === 'search' ? search.search : kind === 'news' ? search.news : [];
  return list[index] ?? null;
}

function list(value: unknown): WebSearchSource[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item) => {
    if (!item || typeof item !== 'object') return [];
    const source = item as Record<string, unknown>;
    if (typeof source.url !== 'string' || !/^https?:\/\//i.test(source.url)) return [];
    return [{
      title: typeof source.title === 'string' ? source.title : '',
      url: source.url,
      content: typeof source.content === 'string' ? source.content : '',
      published: typeof source.published === 'string' ? source.published : null,
      attribution: typeof source.attribution === 'string' ? source.attribution : undefined,
      read: source.read === true,
    }];
  });
}

/**
 * Every finished web_search of these messages by turn. The map keeps its identity while the set of
 * searches is the same, so a streaming reply does not re-render every chip on each delta.
 */
export function useWebSearchSources(messages: LoadedMessageDto[]): WebSearchSources {
  const previous = useRef<{ key: string; sources: WebSearchSources }>({ key: '', sources: EMPTY });
  return useMemo(() => {
    const sources = new Map<number, { search: WebSearchSource[]; news: WebSearchSource[] }>();
    const key: string[] = [];
    for (const message of messages) {
      const tool = message.nativeTool;
      if (tool?.name !== 'web_search' || !tool.result || typeof tool.result !== 'object') continue;
      const result = tool.result as Record<string, unknown>;
      if (typeof result.turn !== 'number') continue;
      const entry = { search: list(result.results), news: list(result.newsResults) };
      sources.set(result.turn, entry);
      key.push(`${result.turn}:${entry.search.length}:${entry.news.length}`);
    }
    const joined = key.join(',');
    if (joined === previous.current.key) return previous.current.sources;
    previous.current = { key: joined, sources: sources.size ? sources : EMPTY };
    return previous.current.sources;
  }, [messages]);
}
