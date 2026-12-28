import { Fragment, useEffect, useMemo, useState } from 'react';
import { ArrowTopRightOnSquareIcon } from '@heroicons/react/16/solid';
import { tokenStyle, type DiffToken } from '@/components/ReviewSheet/diffHighlight';
import { useTranslation } from '@/i18n';
import { languageOf } from '@/pages/ChatPage/panels/panelFiles';
import type { ExplanationPlace } from '@/shared';
import { Line } from './ExplanationText';

/** Syntax colour for the lines of one place, once the grammar is there; plain text until then. */
function useTokens(place: ExplanationPlace): DiffToken[][] | null {
  const [tokens, setTokens] = useState<DiffToken[][] | null>(null);
  const code = useMemo(() => place.lines.map(line => line.text).join('\n'), [place]);
  const language = languageOf(place.path);
  useEffect(() => {
    setTokens(null);
    if (language === 'text') return undefined;
    let live = true;
    void import('@/utils/codePlugin')
      .then(({ highlightTokens }) => highlightTokens(code, language))
      .then(result => { if (live && result) setTokens(result.tokens as unknown as DiffToken[][]); })
      // A grammar that does not load leaves the lines as they were.
      .catch(() => undefined);
    return () => { live = false; };
  }, [code, language]);
  return tokens;
}

/** Shows a place in the pull request's diff, where the page was opened from one. */
export type ShowInDiff = (place: { path: string; line: number; side: 'new' | 'old' }) => void;

/**
 * Lines of the repository as the app read them, with what the explanation says of single lines
 * under those lines. The path and the line numbers are the file's own.
 */
export function CodePlace({ place, onShow }: { place: ExplanationPlace; onShow?: ShowInDiff }) {
  const { t } = useTranslation('explanation');
  const tokens = useTokens(place);
  const notes = useMemo(() => {
    const byLine = new Map<number, string[]>();
    for (const note of place.notes ?? []) byLine.set(note.line, [...(byLine.get(note.line) ?? []), note.text]);
    return byLine;
  }, [place.notes]);
  // Only a line the pull request touched is sure to be in its diff.
  const changed = place.lines.find(line => line.change);
  const range = place.from === place.to ? `${place.from}` : `${place.from}–${place.to}`;
  return (
    <figure className="explain-code" data-side={place.side} data-explain-code={place.path}>
      <figcaption>
        <span className="explain-code__path" dir="ltr" title={place.path}>{place.path}<span>:{range}</span></span>
        <span className="explain-code__side">{t(place.side === 'old' ? 'code.old' : changed ? 'code.new' : 'code.same')}</span>
        {onShow && changed && (
          <button type="button" onClick={() => onShow({ path: place.path, line: changed.n, side: place.side })} title={t('code.showInDiff')} aria-label={t('code.showInDiff')}>
            <ArrowTopRightOnSquareIcon width={14} height={14} aria-hidden="true" />
          </button>
        )}
      </figcaption>
      <div className="explain-code__lines" dir="ltr" tabIndex={0} role="group" aria-label={t('code.lines', { path: place.path, range })}>
        {place.lines.map((line, index) => (
          <Fragment key={line.n}>
            <div className="explain-code__line" data-change={line.change} data-noted={notes.has(line.n) || undefined}>
              <span className="explain-code__n" aria-hidden="true">{line.n}</span>
              <span className="explain-code__text">
                {tokens?.[index]
                  ? tokens[index].map((token, at) => <span key={at} style={tokenStyle(token.htmlStyle)}>{token.content}</span>)
                  : line.text}
                {/* An empty line keeps its height. */}
                {line.text === '' && '\u200b'}
              </span>
            </div>
            {notes.get(line.n)?.map((text, at) => (
              <p key={at} className="explain-code__note" dir="auto"><Line text={text} /></p>
            ))}
          </Fragment>
        ))}
      </div>
    </figure>
  );
}

export function CodePlaces({ places, onShow }: { places?: ExplanationPlace[]; onShow?: ShowInDiff }) {
  if (!places?.length) return null;
  return (
    <div className="explain-codes">
      {places.map((place, index) => <CodePlace key={`${place.path}:${place.side}:${place.from}:${index}`} place={place} onShow={onShow} />)}
    </div>
  );
}
