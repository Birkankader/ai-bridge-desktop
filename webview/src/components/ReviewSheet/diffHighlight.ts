import { useEffect, useMemo, useState, type CSSProperties } from 'react';
import { languageOf } from '@/pages/ChatPage/panels/panelFiles';
import type { DiffCard } from './diffRows';

/** One coloured run of a line: Shiki's style carries the light colour and the dark and modern ones as variables. */
export interface DiffToken {
  content: string;
  htmlStyle?: Record<string, string>;
}

/** Tokens per row of a card, by the row's position; a row absent here is drawn plain. */
export type RowTokens = ReadonlyMap<number, readonly DiffToken[]>;

type Tokenized = { tokens: DiffToken[][] } | null;

/**
 * Colour one stream of lines. The highlighter is the app's own, loaded the first time a diff asks,
 * so a chat that shows none pays for no grammar. A block over its budget or a language it does not
 * know comes back as nothing, and the row stays plain text.
 */
async function tokenize(code: string, language: string): Promise<Tokenized> {
  const { highlightTokens } = await import('@/utils/codePlugin');
  return await highlightTokens(code, language) as unknown as Tokenized;
}

/**
 * Shiki's style for a token, as React takes it: the colour and the theme variables go through as they
 * are, and the kebab-case font keys of a themed token become the names React knows.
 */
export function tokenStyle(style: DiffToken['htmlStyle']): CSSProperties | undefined {
  if (!style) return undefined;
  const result: Record<string, string> = {};
  for (const [key, value] of Object.entries(style)) {
    if (key.startsWith('--')) result[key] = value;
    else result[key.replace(/-([a-z])/g, (_, letter: string) => letter.toUpperCase())] = value;
  }
  return result as CSSProperties;
}

/**
 * The two streams a card is coloured in: what the file reads now (unchanged and added lines) and what
 * it read (unchanged and removed lines). A grammar needs the lines around a line, and a removed line
 * in the middle of the new text would throw its state off.
 */
export function highlightStreams(card: Pick<DiffCard, 'rows'>): Array<{ positions: number[]; code: string }> {
  const positions = (skip: DiffCard['rows'][number]['kind']) =>
    card.rows.flatMap((row, position) => (row.kind === skip ? [] : [position]));
  const stream = (rows: number[]) => ({ positions: rows, code: rows.map((position) => card.rows[position].text).join('\n') });
  const hasRemoved = card.rows.some((row) => row.kind === 'del');
  const hasAdded = card.rows.some((row) => row.kind === 'add');
  return [
    ...(hasAdded || !hasRemoved ? [stream(positions('del'))] : []),
    ...(hasRemoved ? [stream(positions('add'))] : []),
  ];
}

/**
 * Syntax colour for the rows of one diff card, once it is ready: until then, and for a file with no
 * known language, the rows draw as plain text, so nothing waits on the grammar.
 */
export function useRowTokens(card: DiffCard, filePath: string | undefined): RowTokens | null {
  const [tokens, setTokens] = useState<RowTokens | null>(null);
  const language = useMemo(() => (filePath ? languageOf(filePath.replace(/\\/g, '/')) : 'text'), [filePath]);

  useEffect(() => {
    setTokens(null);
    if (language === 'text') return;
    let live = true;
    const streams = highlightStreams(card);
    void Promise.all(streams.map((stream) => tokenize(stream.code, language)))
      .then((results) => {
        if (!live) return;
        const byRow = new Map<number, readonly DiffToken[]>();
        results.forEach((result, index) => {
          if (!result) return;
          streams[index].positions.forEach((position, line) => {
            // The first stream wins an unchanged line; the two read it the same.
            if (!byRow.has(position) && result.tokens[line]) byRow.set(position, result.tokens[line]);
          });
        });
        if (byRow.size > 0) setTokens(byRow);
      })
      // A grammar that fails to load leaves the rows as they were.
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [card, language]);

  return tokens;
}
