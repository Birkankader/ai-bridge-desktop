import { useEffect, useRef, type ReactNode } from 'react';
import { ArrowUturnLeftIcon, ArrowUturnRightIcon } from '@heroicons/react/24/outline';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { useTranslation } from '@/i18n';
import type { RoamState } from './room/Roaming';
import { EMOTES, type Emote, type UseKind, type UseMenu } from './room/uses';
import type { Roam } from './useRoam';

const EMOTE_SIGN: Record<Emote, string> = { wave: '👋', dance: '🕺', clap: '👏', cheer: '🎉' };

type Translate = (key: string, options?: Record<string, unknown>) => string;

/** What one does with something, in words: `off` is a lamp or a fire that is out now. */
export function wordsFor(kind: UseKind | null, menu: UseMenu | null | undefined, off: boolean, t: Translate): string {
  if (menu) return t(`walk.menus.${menu}`);
  if (kind === 'switch') return t(off ? 'walk.uses.switchOn' : 'walk.uses.switchOff');
  return t(`walk.uses.${kind}`);
}

/** The lines written over what is in reach: its key and what it does. */
export function promptLines(state: RoamState | null, off: boolean, t: Translate): { key: string; text: string }[] {
  const near = state?.near;
  if (!near || state.doing || state.carrying || state.ball) return [];
  const lines = [{ key: 'E', text: wordsFor(near.kind, near.menu, off, t) }];
  if (near.carry) lines.push({ key: 'G', text: t('walk.carry') });
  return lines;
}

function Key({ children }: { children: ReactNode }) {
  return (
    <kbd className="rounded-[4px] border border-border-subtle bg-surface-sunken px-1 font-mono text-caption leading-4 text-text-secondary" aria-hidden="true">
      {children}
    </kbd>
  );
}

/** What a figure does sitting down: it gets up from these, and stops the rest. */
const SEATED: ReadonlySet<string> = new Set(['sit', 'rock', 'piano']);

/**
 * What the user can do while their figure walks about the office, over the foot of the room: use what is
 * in reach, carry it, turn and put down what is in hand, roll a snowball at New Year, wave or dance, and go back to the desk. Each
 * button names its key; the keys work while it is shown (useRoam.ts).
 */
export function WalkBar({ roam, off }: { roam: Roam; /** The thing in reach is a lamp or a fire that is out. */ off: boolean }) {
  const { t } = useTranslation('office');
  const bar = useRef<HTMLDivElement>(null);
  // The keyboard leaves whatever button or field had it: the arrows walk now.
  useEffect(() => {
    bar.current?.focus({ preventScroll: true });
  }, []);
  const { state } = roam;
  if (!state) return null;
  const { near, doing, carrying, ball } = state;
  const item = carrying ? t(`shop.items.${carrying.item}`, { defaultValue: carrying.item }) : '';
  return (
    <div
      ref={bar}
      tabIndex={-1}
      role="group"
      aria-label={t('walk.label')}
      className="pointer-events-auto flex min-w-0 items-center gap-1.5 rounded-[14px] bg-surface-overlay/90 px-2 py-1 text-xs text-text-secondary shadow-token-sm outline-none backdrop-blur-sm"
    >
      {carrying ? (
        <>
          <span className="min-w-0 max-w-[160px] shrink truncate font-semibold text-text-primary">{t('walk.carrying', { item })}</span>
          <Button size="sm" variant="primary" onClick={roam.carry} disabled={!carrying.fits} title={carrying.fits ? undefined : t('walk.noPlace')}>
            <Key>G</Key>{t('walk.putDown')}
          </Button>
          <button type="button" className={ICON_BUTTON_CLASS} onClick={() => roam.turn(1)} title={t('walk.turnLeft')} aria-label={t('walk.turnLeft')}>
            <ArrowUturnLeftIcon className="h-4 w-4" aria-hidden="true" />
          </button>
          <button type="button" className={ICON_BUTTON_CLASS} onClick={() => roam.turn(-1)} title={t('walk.turnRight')} aria-label={t('walk.turnRight')}>
            <ArrowUturnRightIcon className="h-4 w-4" aria-hidden="true" />
          </button>
          <Button size="sm" variant="quiet" onClick={roam.back}><Key>Esc</Key>{t('walk.putBack')}</Button>
        </>
      ) : ball ? (
        <>
          <span className="shrink-0 font-semibold text-text-primary">{t('walk.ball')}</span>
          <span
            role="meter"
            aria-label={t('walk.ballSize')}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(ball.size * 100)}
            className="h-1.5 w-16 shrink-0 overflow-hidden rounded-full bg-surface-sunken"
          >
            <span className="block h-full rounded-full bg-accent-primary" style={{ width: `${ball.size * 100}%` }} />
          </span>
          <Button size="sm" variant="primary" onClick={roam.ball}><Key>F</Key>{t(ball.onto ? 'walk.stackBall' : 'walk.putBallDown')}</Button>
          <Button size="sm" variant="quiet" onClick={roam.back}><Key>Esc</Key>{t('walk.dropBall')}</Button>
        </>
      ) : (
        <>
          {doing ? (
            <Button size="sm" onClick={roam.use}><Key>E</Key>{t(SEATED.has(doing) ? 'walk.getUp' : 'walk.finish')}</Button>
          ) : near ? (
            <Button size="sm" onClick={roam.use}><Key>E</Key>{wordsFor(near.kind, near.menu, off, t)}</Button>
          ) : (
            <span className="line-clamp-2 min-w-0 px-1">{t('walk.hint')}</span>
          )}
          {!doing && near?.carry && <Button size="sm" onClick={roam.carry}><Key>G</Key>{t('walk.carry')}</Button>}
          {!doing && state.snow && <Button size="sm" onClick={roam.ball} title={t('walk.rollTitle')}><Key>F</Key>{t('walk.roll')}</Button>}
          <span className="flex shrink-0 items-center" role="group" aria-label={t('walk.emotes.label')}>
            {EMOTES.map((kind, index) => (
              <button
                key={kind}
                type="button"
                className={`${ICON_BUTTON_CLASS} ${doing === kind ? 'bg-surface-pressed' : ''}`}
                onClick={() => roam.emote(kind)}
                title={t('walk.emotes.title', { name: t(`walk.emotes.${kind}`), key: index + 1 })}
                aria-label={t(`walk.emotes.${kind}`)}
              >
                <span aria-hidden="true">{EMOTE_SIGN[kind]}</span>
              </button>
            ))}
          </span>
          <Button size="sm" variant="quiet" onClick={roam.stop} title={t('walk.stopTitle')}>{t('walk.stop')}</Button>
        </>
      )}
      {!roam.shared && <span className="px-1 text-text-tertiary">{t('walk.alone')}</span>}
    </div>
  );
}
