import { useEffect, useRef, useState } from 'react';
import { ArrowPathIcon, CheckCircleIcon, SparklesIcon, UserCircleIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import { AdminCrown } from './AdminCrown';
import {
  BEARDS,
  BODIES,
  CAPE,
  choiceOf,
  CROWN,
  GLASSES,
  HAIR_COLORS,
  HAIR_STYLES,
  dressed,
  lookKey,
  lookOf,
  NO_SEASON_HAT,
  PANTS_COLORS,
  randomChoice,
  SHIRT_COLORS,
  SKIN_TONES,
  type Body,
  type Look,
  type LookChoice,
} from './room/look';
import { Portrait } from './room/portrait';
import { SANTA_HAT } from './room/wear';
import type { ShopOutcome } from './useOffice';

interface Props {
  /** The user's id in the office: the automatic look is made from it. */
  id: string;
  /** The look the server keeps for the user; null when they chose none. */
  saved: LookChoice | null;
  connected: boolean;
  night: boolean;
  /** Whether the office server keeps looks at all. */
  keepsLooks: boolean;
  /** The user is an office admin: the crown and the cape are theirs to wear. */
  admin?: boolean;
  /** The room is dressed for New Year: everyone wears a Santa hat, which the user may take off. */
  newYear?: boolean;
  /** The look being edited, drawn on the user's own figure in the room; null before editing. */
  draft: LookChoice | null;
  onDraft: (draft: LookChoice | null) => void;
  save: (look: LookChoice | null) => Promise<ShopOutcome>;
}

/** The look the user has now, every choice written out. */
export function currentChoice(id: string, saved: LookChoice | null): LookChoice {
  return choiceOf(lookOf(id, saved));
}

/** A change of one choice; a build other than a man's has no beard. */
export function withChoice(choice: LookChoice, key: string, value: string): LookChoice {
  const next = { ...choice, [key]: value };
  if (key === 'body' && value !== 'man') next.beard = 'none';
  return next;
}

/** A look with the crown or the cape put on or taken off; a look without one says nothing of it. */
export function withWorn(choice: LookChoice, piece: { key: string; value: string }, on: boolean): LookChoice {
  const next = { ...choice };
  if (on) next[piece.key] = piece.value;
  else delete next[piece.key];
  return next;
}

/** What of the crown, the cape and the season's hat a look wears: kept when the rest is picked at random. */
function worn(choice: LookChoice): LookChoice {
  return Object.fromEntries([CROWN, CAPE, NO_SEASON_HAT].filter(piece => choice[piece.key] === piece.value).map(piece => [piece.key, piece.value]));
}

function Options({ label, values, value, name, onChange }: {
  label: string;
  values: readonly string[];
  value: string;
  name: (value: string) => string;
  onChange: (value: string) => void;
}) {
  return (
    <div className="space-y-1.5" role="group" aria-label={label}>
      <p className="m-0 text-xs font-medium text-text-secondary">{label}</p>
      <div className="flex flex-wrap gap-1">
        {values.map(option => (
          <button
            key={option}
            type="button"
            aria-pressed={value === option}
            onClick={() => onChange(option)}
            className={`rounded-full border px-2.5 py-0.5 text-2xs font-medium transition-colors ${value === option
              ? 'border-accent-primary bg-accent-primary-subtle text-text-primary'
              : 'border-border-subtle text-text-secondary hover:bg-surface-hover'}`}
          >
            {name(option)}
          </button>
        ))}
      </div>
    </div>
  );
}

function Swatches({ label, colors, value, onChange }: {
  label: string;
  colors: readonly string[];
  value: string;
  onChange: (value: string) => void;
}) {
  const { t } = useTranslation('office');
  return (
    <div className="space-y-1.5" role="group" aria-label={label}>
      <p className="m-0 text-xs font-medium text-text-secondary">{label}</p>
      <div className="flex flex-wrap gap-1.5">
        {colors.map((color, index) => {
          const chosen = value.toLowerCase() === color;
          return (
            <button
              key={color}
              type="button"
              aria-pressed={chosen}
              aria-label={t('look.colour', { name: label, n: index + 1 })}
              onClick={() => onChange(color)}
              className={`h-6 w-6 rounded-full border transition-shadow ${chosen
                ? 'border-surface-base ring-2 ring-accent-primary'
                : 'border-border-subtle hover:ring-1 hover:ring-border-default'}`}
              style={{ backgroundColor: color }}
            />
          );
        })}
      </div>
    </div>
  );
}

/** The figure as the room shows it: at New Year in a Santa hat unless it was taken off. */
function portraitOf(id: string, choice: LookChoice, newYear: boolean): Look {
  const look = lookOf(id, choice);
  return newYear && look.seasonHat ? dressed(look, { hat: SANTA_HAT }) : look;
}

/** The figure from the front, drawn again when the look changes; nothing where WebGL cannot draw. */
function FigurePortrait({ look, lookId, night, label }: { look: Look; lookId: string; night: boolean; label: string }) {
  // The portrait draws on a canvas of its own in this box, and takes it away when done.
  const box = useRef<HTMLDivElement>(null);
  const portrait = useRef<Portrait | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    if (!box.current) return undefined;
    try {
      portrait.current = new Portrait(box.current);
    } catch {
      setFailed(true);
    }
    return () => {
      portrait.current?.dispose();
      portrait.current = null;
    };
  }, []);

  useEffect(() => {
    portrait.current?.draw(look, night);
    // `look` is made again at every render; `lookId` says when it changed.
  }, [lookId, night]); // eslint-disable-line react-hooks/exhaustive-deps

  if (failed) return null;
  return (
    <div className="shrink-0 overflow-hidden rounded-[12px] border border-border-subtle bg-surface-overlay shadow-token-sm">
      <div ref={box} role="img" aria-label={label} className="h-[180px] w-full" />
    </div>
  );
}

/**
 * The user's figure in the room: its build, skin, hair, beard, glasses and clothes. What is chosen
 * is drawn at once on the user's own figure, which only they see until they save; the office server
 * keeps the saved look and shows it to everyone.
 */
export function LookPanel({ id, saved, connected, night, keepsLooks, admin = false, newYear = false, draft, onDraft, save }: Props) {
  const { t } = useTranslation('office');
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ tone: 'ok' | 'error'; text: string } | null>(null);
  const usable = connected && keepsLooks && id !== '';
  const now = currentChoice(id, saved);
  const nowKey = lookKey(now);

  useEffect(() => {
    if (usable && !draft) onDraft(now);
    // Start from the look the user has, once; `now` is made again at every render.
  }, [usable, draft, nowKey]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!usable) {
    return (
      <section aria-labelledby="office-look-title" className="space-y-2">
        <h2 id="office-look-title" className="m-0 flex items-center gap-2 text-sm font-semibold text-text-primary">
          <UserCircleIcon className="h-4 w-4 text-text-tertiary" aria-hidden="true" />{t('look.title')}
        </h2>
        <p className="m-0 text-xs leading-relaxed text-text-secondary">{t(connected ? 'look.noLooks' : 'look.notConnected')}</p>
      </section>
    );
  }

  const choice = draft ?? now;
  const changed = lookKey(choice) !== nowKey;
  const set = (key: string) => (value: string) => {
    setMessage(null);
    onDraft(withChoice(choice, key, value));
  };
  const wear = (piece: { key: string; value: string }) => (value: string) => {
    setMessage(null);
    onDraft(withWorn(choice, piece, value === 'on'));
  };

  const run = async (look: LookChoice | null, done: string) => {
    setBusy(true);
    setMessage(null);
    try {
      const outcome = await save(look);
      if (outcome.refused) {
        setMessage({ tone: 'error', text: t(`look.refused.${outcome.refused}`, { defaultValue: t('look.refused.other') }) });
      } else {
        if (!look) onDraft(currentChoice(id, null));
        setMessage({ tone: 'ok', text: done });
      }
    } catch (error) {
      setMessage({ tone: 'error', text: error instanceof Error ? error.message : String(error) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <section aria-labelledby="office-look-title" className="flex min-h-0 flex-col gap-4">
      <div className="space-y-1">
        <h2 id="office-look-title" className="m-0 flex items-center gap-2 text-sm font-semibold text-text-primary">
          <UserCircleIcon className="h-4 w-4 text-text-tertiary" aria-hidden="true" />{t('look.title')}
        </h2>
        <p className="m-0 text-caption leading-snug text-text-tertiary">{t('look.intro')}</p>
      </div>
      <FigurePortrait look={portraitOf(id, choice, newYear)} lookId={`${lookKey(choice)}|${newYear}`} night={night} label={t('look.portrait')} />
      {newYear && (
        <section aria-labelledby="office-look-season" className="space-y-2.5 rounded-[10px] border border-[#c8202b]/40 bg-[#c8202b]/10 p-2.5">
          <div className="space-y-1">
            <h3 id="office-look-season" className="m-0 text-xs font-semibold text-text-primary">{t('look.season.title')}</h3>
            <p className="m-0 text-caption leading-snug text-text-tertiary">{t('look.season.hint')}</p>
          </div>
          <Options
            label={t('look.season.hat')}
            values={['on', 'off']}
            value={choice[NO_SEASON_HAT.key] === NO_SEASON_HAT.value ? 'off' : 'on'}
            name={v => t(`look.season.wear.${v}`)}
            onChange={value => {
              setMessage(null);
              onDraft(withWorn(choice, NO_SEASON_HAT, value === 'off'));
            }}
          />
        </section>
      )}

      <Options label={t('look.body')} values={BODIES} value={choice.body} name={v => t(`look.bodies.${v}`)} onChange={set('body')} />
      <Swatches label={t('look.skin')} colors={SKIN_TONES} value={choice.skin} onChange={set('skin')} />
      <Options label={t('look.hairStyle')} values={HAIR_STYLES} value={choice.hairStyle} name={v => t(`look.hairStyles.${v}`)} onChange={set('hairStyle')} />
      <Swatches label={t('look.hairColor')} colors={HAIR_COLORS} value={choice.hairColor} onChange={set('hairColor')} />
      {choice.body === 'man' && (
        <Options label={t('look.beard')} values={BEARDS} value={choice.beard} name={v => t(`look.beards.${v}`)} onChange={set('beard')} />
      )}
      <Options label={t('look.glasses')} values={GLASSES} value={choice.glasses} name={v => t(`look.glassesKinds.${v}`)} onChange={set('glasses')} />
      <Options label={t('look.headphones')} values={['off', 'on']} value={choice.headphones} name={v => t(`look.headphonesKinds.${v}`)} onChange={set('headphones')} />
      <Swatches label={t('look.shirt')} colors={SHIRT_COLORS} value={choice.shirt} onChange={set('shirt')} />
      <Swatches label={t('look.pants')} colors={PANTS_COLORS} value={choice.pants} onChange={set('pants')} />
      {admin && (
        <section aria-labelledby="office-look-admin" className="space-y-2.5 rounded-[10px] border border-[#e0a82e]/60 bg-[#e0a82e]/10 p-2.5">
          <div className="space-y-1">
            <h3 id="office-look-admin" className="m-0 flex items-center gap-1.5 text-xs font-semibold text-text-primary">
              <AdminCrown />{t('look.admin.title')}
            </h3>
            <p className="m-0 text-caption leading-snug text-text-tertiary">{t('look.admin.hint')}</p>
          </div>
          <Options label={t('look.admin.crown')} values={['off', 'on']} value={choice[CROWN.key] === CROWN.value ? 'on' : 'off'} name={v => t(`look.admin.wear.${v}`)} onChange={wear(CROWN)} />
          <Options label={t('look.admin.cape')} values={['off', 'on']} value={choice[CAPE.key] === CAPE.value ? 'on' : 'off'} name={v => t(`look.admin.wear.${v}`)} onChange={wear(CAPE)} />
        </section>
      )}

      <div className="sticky -bottom-4 -mx-4 -mb-4 space-y-2 border-t border-border-default bg-surface-sunken/95 px-4 py-3 backdrop-blur-sm" aria-live="polite">
        <div className="flex gap-2">
          <Button
            variant="line"
            size="md"
            className="flex-1"
            disabled={busy}
            onClick={() => {
              setMessage(null);
              // The crown and the cape are not a matter of chance.
              onDraft({ ...randomChoice(choice.body as Body), ...worn(choice) });
            }}
          >
            <SparklesIcon className="h-4 w-4" aria-hidden="true" />{t('look.random')}
          </Button>
          <Button variant="primary" size="md" className="flex-1" disabled={busy || !changed} onClick={() => void run(choice, t('look.saved'))}>
            {t('look.save')}
          </Button>
        </div>
        {changed && <p className="m-0 text-caption text-text-tertiary">{t('look.previewing')}</p>}
        {saved && (
          <Button variant="quiet" size="sm" disabled={busy} onClick={() => void run(null, t('look.resetDone'))}>
            <ArrowPathIcon className="h-3.5 w-3.5" aria-hidden="true" />{t('look.reset')}
          </Button>
        )}
        {message && (
          <p
            role={message.tone === 'error' ? 'alert' : 'status'}
            className={`m-0 flex items-start gap-1.5 text-xs ${message.tone === 'error' ? 'text-state-error-fg' : 'text-text-secondary'}`}
          >
            {message.tone === 'ok' && <CheckCircleIcon className="mt-px h-4 w-4 shrink-0 text-[#3fb468]" aria-hidden="true" />}
            {message.text}
          </p>
        )}
      </div>
    </section>
  );
}
