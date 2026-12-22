import { createContext, lazy, Suspense, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import toast from 'react-hot-toast';
import { TrophyIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { clockOffsetOf, readShop, roomPeople, type OfficeView } from '../officeTypes';
import { useOffice } from '../useOffice';
import { FoosballDialog } from './FoosballDialog';
import { INVITE_MS, invitationFor, matchAt, readFoosball, readMatch, sideOf, type Foosball, type FoosballMatch } from './foosball';
import { LEVELS, type Level } from './opponent';

// The game draws with Three.js, which only a match needs.
const FoosballGame = lazy(() => import('./FoosballGame'));

/** Which match this window plays, kept for as long as the window: a page loaded again goes on with it. */
const MINE_KEY = 'aibridge:officeFoosball';

interface Mine {
  id: number;
  level: Level | null;
}

function readMine(): Mine | null {
  try {
    const kept = JSON.parse(window.sessionStorage.getItem(MINE_KEY) ?? 'null') as Partial<Mine> | null;
    return typeof kept?.id === 'number' ? { id: kept.id, level: LEVELS.find(level => level === kept.level) ?? null } : null;
  } catch {
    return null;
  }
}

function writeMine(mine: Mine | null): void {
  try {
    if (mine) window.sessionStorage.setItem(MINE_KEY, JSON.stringify(mine));
    else window.sessionStorage.removeItem(MINE_KEY);
  } catch {
    // Without a session storage a page loaded again cannot go on with its match.
  }
}

export interface OfficeFoosball {
  /** The office's table; null for an office without one, or with it closed. */
  foosball: Foosball | null;
  /** Opens the table with the id `table` before a game, `person` first among the people to call. */
  open: (table: number, person?: string) => void;
  /** The match on this window's screen. */
  playing: number | null;
  /** Takes up the user's own match in this window. */
  resume: (match: FoosballMatch) => void;
}

const NONE: OfficeFoosball = { foosball: null, open: () => undefined, playing: null, resume: () => undefined };
const FoosballContext = createContext<OfficeFoosball>(NONE);

/** The office's foosball as {@link OfficeFoosballProvider} has it; none outside of it. */
export function useOfficeFoosball(): OfficeFoosball {
  return useContext(FoosballContext);
}

/** Seconds left of an invitation, counted while it shows. */
function useSecondsLeft(match: FoosballMatch, offset: number): number {
  const left = () => Math.max(0, Math.ceil((match.since + INVITE_MS - (Date.now() + offset)) / 1000));
  const [seconds, setSeconds] = useState(left);
  useEffect(() => {
    const timer = window.setInterval(() => setSeconds(left()), 500);
    return () => window.clearInterval(timer);
  }, [match.id, match.since, offset]); // eslint-disable-line react-hooks/exhaustive-deps
  return seconds;
}

/**
 * Foosball for the whole app, on whichever page the user is: the table's dialog, an invitation from a
 * colleague, the wait for one's own, and the match itself over the window.
 */
export function OfficeFoosballProvider({ children }: { children: ReactNode }) {
  const { t, i18n } = useTranslation('office');
  const { send } = useBridge();
  const { view, buyCoin, askFoosball } = useOffice();
  const [opened, setOpened] = useState<{ table: number; person: string | null } | null>(null);
  const [mine, setMine] = useState<Mine | null>(readMine);
  const [shown, setShown] = useState<FoosballMatch | null>(null);
  const key = JSON.stringify(readFoosball(view));
  const foosball = useMemo(() => readFoosball(view), [key]); // eslint-disable-line react-hooks/exhaustive-deps
  const me = view?.me.id ?? null;
  const offset = clockOffsetOf(view);
  const connected = view?.enabled === true && view.status.phase === 'connected';
  const nameOf = useCallback((id: string) => view?.people.find(person => person.id === id)?.name || id, [view]);
  const own = mine ? foosball?.matches.find(match => match.id === mine.id) ?? null : null;

  const keep = useCallback((next: Mine | null) => {
    writeMine(next);
    setMine(next);
  }, []);

  /** Why the server or the core said no, in words. */
  const ask = useCallback(async (question: () => Promise<{ view: OfficeView; refused?: string }>): Promise<{ why: string | null; view?: OfficeView }> => {
    try {
      const outcome = await question();
      if (!outcome.refused) return { why: null, view: outcome.view };
      return { why: t(`foosball.refused.${outcome.refused}`, { defaultValue: t(`shop.refused.${outcome.refused}`, { defaultValue: t('shop.refused.other') }) }) };
    } catch (error) {
      return { why: error instanceof Error ? error.message : String(error) };
    }
  }, [t]);

  const play = useCallback(async (table: number, to: string | null, level: Level): Promise<string | null> => {
    const { why, view: next } = await ask(() => askFoosball(MessageType.START_OFFICE_FOOSBALL, { table, ...(to ? { to } : {}) }));
    const match = readMatch((next as { match?: unknown } | undefined)?.match);
    if (why === null && match) {
      keep({ id: match.id, level: to ? null : level });
      setOpened(null);
    }
    return why;
  }, [ask, askFoosball, keep]);

  const leave = useCallback((id: number) => {
    keep(null);
    setShown(null);
    void ask(() => askFoosball(MessageType.LEAVE_OFFICE_FOOSBALL, { match: id }));
  }, [ask, askFoosball, keep]);

  const accept = async (match: FoosballMatch) => {
    const { why } = await ask(() => askFoosball(MessageType.ACCEPT_OFFICE_FOOSBALL, { match: match.id }));
    if (why === null) {
      setOpened(null);
      keep({ id: match.id, level: null });
    } else {
      toast.error(why);
    }
  };

  // The user's match begins: over the window, until they close it there.
  const begun = own?.stage === 'playing' ? own : null;
  useEffect(() => {
    if (begun) setShown(current => (current?.id === begun.id ? current : begun));
  }, [begun]);

  // An invitation of the user's that is gone from the view before it was played: no, or no answer.
  const waited = useRef<FoosballMatch | null>(null);
  useEffect(() => {
    if (own?.stage === 'invited') {
      waited.current = own;
      return;
    }
    const last = waited.current;
    waited.current = null;
    if (!last || own || foosball === null || mine?.id !== last.id) return;
    keep(null);
    const name = nameOf(last.to ?? '');
    toast(t(Date.now() + offset >= last.since + INVITE_MS - 1500 ? 'foosball.noAnswer' : 'foosball.declined', { name }));
  }, [own, foosball]); // eslint-disable-line react-hooks/exhaustive-deps

  const invitation = shown === null ? invitationFor(foosball, me) : null;
  const waiting = own?.stage === 'invited' && own.by === me ? own : null;
  const side = shown ? sideOf(shown, me) : null;
  const match = opened ? matchAt(foosball, opened.table) : null;
  const blocked = !connected ? t('acts.notConnected') : match ? t('foosball.refused.tableBusy') : null;
  const value = useMemo<OfficeFoosball>(() => ({
    foosball,
    open: (table, person) => setOpened({ table, person: person ?? null }),
    playing: shown?.id ?? null,
    resume: one => keep({ id: one.id, level: one.to === null ? 'normal' : null }),
  }), [foosball, shown, keep]);

  return (
    <FoosballContext.Provider value={value}>
      {children}
      {opened && foosball && !shown && (
        <FoosballDialog
          foosball={foosball}
          people={roomPeople(view)}
          me={me}
          person={opened.person}
          balance={readShop(view)?.wallet.balance ?? 0}
          locale={i18n.language}
          nameOf={nameOf}
          blocked={blocked}
          onBuyCoin={async () => (await ask(buyCoin)).why}
          onPlay={(to, level) => play(opened.table, to, level)}
          onClose={() => setOpened(null)}
        />
      )}
      {(invitation || waiting) && !shown && (
        <div className="pointer-events-none fixed bottom-4 end-4 z-[60] flex w-[min(340px,calc(100vw-2rem))] flex-col gap-2">
          {waiting && (
            <CallCard match={waiting} offset={offset} text={t('foosball.waiting', { name: nameOf(waiting.to ?? '') })}>
              <Button variant="line" size="md" onClick={() => leave(waiting.id)}>{t('foosball.takeBack')}</Button>
            </CallCard>
          )}
          {invitation && (
            <CallCard match={invitation} offset={offset} text={t('foosball.invited', { name: nameOf(invitation.by) })} urgent>
              <Button variant="quiet" size="md" onClick={() => leave(invitation.id)}>{t('foosball.decline')}</Button>
              <Button variant="primary" size="md" onClick={() => void accept(invitation)}>{t('foosball.accept')}</Button>
            </CallCard>
          )}
        </div>
      )}
      {shown && side !== null && (
        <Suspense fallback={null}>
          <FoosballGame
            key={shown.id}
            match={shown}
            side={side}
            level={mine?.level ?? null}
            names={[nameOf(shown.by), shown.to ? nameOf(shown.to) : t('foosball.computerName', { level: t(`foosball.levels.${mine?.level ?? 'normal'}`) })]}
            send={send}
            onLeave={() => leave(shown.id)}
            onClose={() => {
              keep(null);
              setShown(null);
            }}
            onAgain={() => {
              keep(null);
              setShown(null);
              setOpened({ table: shown.table, person: side === 0 ? shown.to : shown.by });
            }}
          />
        </Suspense>
      )}
    </FoosballContext.Provider>
  );
}

function CallCard({ match, offset, text, urgent = false, children }: {
  match: FoosballMatch;
  offset: number;
  text: string;
  urgent?: boolean;
  children: ReactNode;
}) {
  const { t } = useTranslation('office');
  const seconds = useSecondsLeft(match, offset);
  return (
    <section role={urgent ? 'alertdialog' : 'status'} aria-label={text}
      className="pointer-events-auto rounded-[14px] border border-border-default bg-surface-raised p-4 shadow-lg">
      <div className="flex items-start gap-3">
        <span aria-hidden="true" className="grid h-8 w-8 shrink-0 place-items-center rounded-full bg-accent-primary-subtle text-accent-primary-hover">
          <TrophyIcon className="h-4 w-4" />
        </span>
        <p className="m-0 min-w-0 flex-1 text-sm text-text-primary">
          {text}
          <span aria-hidden="true" className="block text-caption tabular-nums text-text-tertiary">{t('foosball.secondsLeft', { count: seconds })}</span>
        </p>
      </div>
      <div className="mt-3 flex justify-end gap-2">{children}</div>
    </section>
  );
}
