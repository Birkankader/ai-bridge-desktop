import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { ArrowRightStartOnRectangleIcon, SpeakerWaveIcon, SpeakerXMarkIcon } from '@heroicons/react/24/outline';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { Dialog } from '@/components/Dialog';
import { useTranslation } from '@/i18n';
import type { FoosballMatch } from './foosball';
import type { Send } from './link';
import type { Level } from './opponent';
import { MatchRunner, type RunnerState } from './runner';
import type { Side } from './sim';
import { Sounds, writeSoundOn } from './sounds';
import { TableScene, TEAM_COLORS } from './tableScene';

/** How fast the arrow keys slide the rods, in ways from one end to the middle a second. */
const KEY_SPEED = 4;

export interface FoosballGameProps {
  match: FoosballMatch;
  side: Side;
  /** How well the computer plays; null against a person. */
  level: Level | null;
  /** The names of the one who started and of the other side. */
  names: [string, string];
  send: Send;
  /** Leaves the match while it runs: the other player wins it. */
  onLeave: () => void;
  onClose: () => void;
  /** Another game for another coin; not offered when it cannot be. */
  onAgain?: () => void;
}

/**
 * A foosball match over the whole window: the table from the user's own side, the score, and what to do
 * when it is over. Escape opens the way out rather than taking it; against the computer the game waits then.
 */
export default function FoosballGame({ match, side, level, names, send, onLeave, onClose, onAgain }: FoosballGameProps) {
  const { t } = useTranslation('office');
  const box = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLDivElement>(null);
  const runner = useRef<MatchRunner | null>(null);
  const scene = useRef<TableScene | null>(null);
  const sounds = useRef<Sounds | null>(null);
  const [state, setState] = useState<RunnerState | null>(null);
  const [asking, setAsking] = useState(false);
  const [failed, setFailed] = useState(false);
  const [soundOn, setSoundOn] = useState(true);
  const first = useRef({ match, side, level, send });
  const solo = match.to === null;
  const over = state?.end ?? null;

  useEffect(() => {
    const element = box.current;
    if (!element) return undefined;
    const noise = new Sounds();
    sounds.current = noise;
    setSoundOn(noise.on);
    noise.wake();
    let table: TableScene;
    try {
      table = new TableScene(element, first.current.side);
    } catch (error) {
      console.warn('[office] the foosball table could not be drawn', error);
      setFailed(true);
      return undefined;
    }
    scene.current = table;
    const run = new MatchRunner({ ...first.current, onState: setState });
    runner.current = run;
    const keys = new Set<string>();
    const mine = first.current.side;
    const isKey = (code: string) => ['ArrowUp', 'ArrowDown', 'KeyW', 'KeyS'].includes(code);
    const down = (event: KeyboardEvent) => {
      // A button of the page that has the keyboard keeps its own keys.
      if (event.target instanceof HTMLButtonElement) return;
      if (event.code === 'Space') {
        event.preventDefault();
        if (!event.repeat) run.press();
      } else if (isKey(event.code)) {
        event.preventDefault();
        keys.add(event.code);
      }
    };
    const up = (event: KeyboardEvent) => {
      keys.delete(event.code);
      if (event.code === 'Space') run.release();
    };
    const blur = () => {
      keys.clear();
      run.relax();
    };
    window.addEventListener('keydown', down);
    window.addEventListener('keyup', up);
    window.addEventListener('blur', blur);
    let frame = 0;
    let last = performance.now();
    let heard = { hits: run.game.hits, knocks: run.game.knocks, goals: run.game.score[0] + run.game.score[1], over: false };
    const draw = (time: number) => {
      const seconds = Math.min(0.1, Math.max(0, (time - last) / 1000));
      last = time;
      const away = (keys.has('ArrowUp') || keys.has('KeyW') ? 1 : 0) - (keys.has('ArrowDown') || keys.has('KeyS') ? 1 : 0);
      if (away !== 0) run.slide(run.slid + away * KEY_SPEED * seconds * (mine === 0 ? -1 : 1));
      run.tick(seconds);
      const { hits, knocks, score, phase, scorer } = run.game;
      const goals = score[0] + score[1];
      if (hits !== heard.hits) noise.kick();
      else if (knocks !== heard.knocks) noise.knock();
      if (goals > heard.goals && scorer !== null) {
        noise.goal(scorer === mine);
        table.celebrate(scorer);
      }
      if (phase === 'over' && !heard.over) noise.end(score[mine] > score[mine === 0 ? 1 : 0]);
      heard = { hits, knocks, goals, over: heard.over || phase === 'over' };
      table.render(run.game, run.shown, seconds);
      frame = requestAnimationFrame(draw);
    };
    frame = requestAnimationFrame(draw);
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener('keydown', down);
      window.removeEventListener('keyup', up);
      window.removeEventListener('blur', blur);
      run.stop();
      table.dispose();
      noise.dispose();
      runner.current = null;
      scene.current = null;
    };
  }, []);

  const ask = useCallback((open: boolean) => {
    setAsking(open);
    const run = runner.current;
    if (!run) return;
    run.relax();
    if (solo) run.paused = open;
    if (!open) field.current?.focus();
  }, [solo]);
  const escape = () => {
    if (over !== null || failed) onClose();
    else ask(!asking);
  };

  const point = (event: ReactPointerEvent) => {
    if (scene.current) runner.current?.slide(scene.current.slideAt(event.clientY));
  };
  const other = side === 0 ? 1 : 0;
  const score = state?.score ?? match.score;
  const won = state?.winner === side;
  const title = over === 'gone' ? t('foosball.game.gone')
    : state?.winner === null || state === null ? t('foosball.game.ended')
      : won ? t('foosball.game.won') : t('foosball.game.lost', { name: names[other] });
  const detail = over === 'left' && won ? t('foosball.game.theyLeft', { name: names[other] }) : null;

  return (
    <Dialog label={t('foosball.game.label')} onClose={() => undefined} onEscape={escape} initialFocus={field}
      className="relative h-[calc(100dvh-2rem)] w-full overflow-hidden rounded-[14px] border border-border-default bg-[#1b2029] text-white shadow-lg">
      <div
        ref={field}
        tabIndex={-1}
        className={`absolute inset-0 touch-none select-none focus:outline-none ${asking || over !== null ? '' : 'cursor-none'}`}
        data-testid="foosball-field"
        onPointerMove={point}
        onPointerDown={event => {
          sounds.current?.wake();
          point(event);
          if (event.button !== 0) return;
          event.currentTarget.setPointerCapture?.(event.pointerId);
          runner.current?.press();
        }}
        onPointerUp={event => { if (event.button === 0) runner.current?.release(); }}
        onPointerCancel={() => runner.current?.relax()}
        onContextMenu={event => event.preventDefault()}
      >
        <div ref={box} className="absolute inset-0" />
      </div>

      <header className="pointer-events-none absolute inset-x-0 top-0 flex items-start justify-between gap-3 bg-gradient-to-b from-black/55 to-transparent p-4">
        <span className="w-20 shrink-0" aria-hidden="true" />
        {/* The user's own side at the left: they attack to the right, whichever side of the table they stand on. */}
        <div role="status" className="flex min-w-0 items-center gap-3" aria-label={t('foosball.game.score', {
          a: names[side], b: names[other], x: score[side], y: score[other],
        })}>
          {[side, other].map((one, i) => (
            <div key={one} className={`flex min-w-0 items-center gap-2 ${i === 1 ? 'flex-row-reverse' : ''}`}>
              <span className="h-2.5 w-2.5 shrink-0 rounded-full" style={{ background: TEAM_COLORS[one] }} aria-hidden="true" />
              <span className="max-w-[180px] truncate text-sm text-white/85">{names[one]}</span>
              <span className="text-3xl font-semibold tabular-nums leading-none">{score[one]}</span>
              {i === 0 && <span className="text-xl text-white/45" aria-hidden="true">–</span>}
            </div>
          ))}
        </div>
        <div className="pointer-events-auto flex w-20 shrink-0 justify-end gap-1">
          <button
            type="button"
            className={`${ICON_BUTTON_CLASS} text-white/80`}
            aria-pressed={!soundOn}
            title={t(soundOn ? 'foosball.game.mute' : 'foosball.game.unmute')}
            aria-label={t(soundOn ? 'foosball.game.mute' : 'foosball.game.unmute')}
            onClick={event => {
              const on = !soundOn;
              setSoundOn(on);
              writeSoundOn(on);
              if (sounds.current) sounds.current.on = on;
              event.currentTarget.blur();
              field.current?.focus();
            }}
          >
            {soundOn ? <SpeakerWaveIcon className="h-4 w-4" aria-hidden="true" /> : <SpeakerXMarkIcon className="h-4 w-4" aria-hidden="true" />}
          </button>
          <button
            type="button"
            className={`${ICON_BUTTON_CLASS} text-white/80`}
            title={t('foosball.game.leave')}
            aria-label={t('foosball.game.leave')}
            onClick={escape}
          >
            <ArrowRightStartOnRectangleIcon className="h-4 w-4" aria-hidden="true" />
          </button>
        </div>
      </header>

      {over === null && !failed && (
        <p className="pointer-events-none absolute inset-x-0 bottom-0 m-0 bg-gradient-to-t from-black/55 to-transparent px-4 pb-3 pt-6 text-center text-xs text-white/70">
          {t('foosball.game.hint')}
        </p>
      )}
      {(state?.waiting ?? !solo) && !failed && !asking && over === null && (
        <p role="status" className="pointer-events-none absolute inset-x-0 top-1/2 m-0 -translate-y-1/2 text-center">
          <span className="rounded-full bg-black/65 px-4 py-2 text-sm">{t('foosball.game.waiting', { name: names[other] })}</span>
        </p>
      )}
      {(asking || over !== null || failed) && (
        <div className="absolute inset-0 grid place-items-center bg-black/45 p-4">
          <section className="w-full max-w-sm rounded-[14px] border border-border-default bg-surface-raised p-5 text-center text-text-primary shadow-lg">
            <h2 className="m-0 text-lg font-semibold" role={over !== null ? 'status' : undefined}>
              {failed ? t('room.noWebgl') : over !== null ? title : t('foosball.game.leaveTitle')}
            </h2>
            {over !== null && over !== 'gone' && (
              <p className="m-0 mt-1 text-2xl font-semibold tabular-nums">{score[side]} – {score[other]}</p>
            )}
            {over === null && !failed && (
              <p className="m-0 mt-1 text-sm text-text-secondary">
                {t(solo ? 'foosball.game.leaveSolo' : 'foosball.game.leaveBody', { name: names[other] })}
              </p>
            )}
            {detail && <p className="m-0 mt-1 text-sm text-text-secondary">{detail}</p>}
            <div className="mt-4 flex flex-wrap justify-center gap-2">
              {over !== null || failed ? (
                <>
                  <Button variant="quiet" size="lg" onClick={failed && over === null ? onLeave : onClose}>{t('foosball.close')}</Button>
                  {onAgain && over !== null && <Button variant="primary" size="lg" onClick={onAgain}>{t('foosball.game.again')}</Button>}
                </>
              ) : (
                <>
                  <Button variant="quiet" size="lg" onClick={onLeave}>{t('foosball.game.leave')}</Button>
                  <Button variant="primary" size="lg" autoFocus onClick={() => ask(false)}>{t('foosball.game.goOn')}</Button>
                </>
              )}
            </div>
          </section>
        </div>
      )}
    </Dialog>
  );
}
