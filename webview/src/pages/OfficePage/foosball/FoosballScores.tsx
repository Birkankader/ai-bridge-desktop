import { useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import type { FoosballMatch } from './foosball';
import { openLink, WATCH_EVERY } from './link';

/** Matches watched at once; a third table's players still stand at it. */
const MOST = 2;

interface Props {
  matches: readonly FoosballMatch[];
  /** Whether the table in the room moves; a still room asks for no frames. */
  moving: boolean;
  nameOf: (id: string) => string;
  /** A newer frame of a match, for its table in the room. */
  onFrame: (match: FoosballMatch, frame: number[]) => void;
}

/** What is played in the office now, over the room: who against whom and the score, live. */
export function FoosballScores({ matches, moving, nameOf, onFrame }: Props) {
  const playing = matches.filter(match => match.stage === 'playing').slice(0, MOST);
  if (playing.length === 0) return null;
  return (
    <div className="pointer-events-none absolute start-3 top-3 flex flex-col items-start gap-1">
      {playing.map(match => <Score key={match.id} match={match} moving={moving} nameOf={nameOf} onFrame={onFrame} />)}
    </div>
  );
}

function Score({ match, moving, nameOf, onFrame }: Omit<Props, 'matches'> & { match: FoosballMatch }) {
  const { t } = useTranslation('office');
  const { send } = useBridge();
  const [score, setScore] = useState(match.score);
  const visible = usePageVisible();
  const watched = moving && visible;
  useEffect(() => {
    if (!watched) return undefined;
    return openLink({
      send,
      match: match.id,
      every: WATCH_EVERY,
      onFrame: frame => onFrame(match, frame),
      onMatch: now => setScore(before => (before[0] === now.score[0] && before[1] === now.score[1] ? before : now.score)),
      onGone: () => undefined,
    });
  }, [watched, send, match.id, onFrame]); // eslint-disable-line react-hooks/exhaustive-deps
  const [a, b] = watched ? score : match.score;
  return (
    <span className="rounded-full bg-surface-overlay/80 px-2.5 py-1 text-xs tabular-nums text-text-secondary shadow-token-sm backdrop-blur-sm" data-testid="foosball-score">
      {t('foosball.live', { a: nameOf(match.by), b: match.to ? nameOf(match.to) : t('foosball.computerShort'), x: a, y: b })}
    </span>
  );
}

function usePageVisible(): boolean {
  const [visible, setVisible] = useState(() => !document.hidden);
  useEffect(() => {
    const changed = () => setVisible(!document.hidden);
    document.addEventListener('visibilitychange', changed);
    return () => document.removeEventListener('visibilitychange', changed);
  }, []);
  return visible;
}
