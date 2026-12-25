import { useEffect, useState } from 'react';
import { TrophyIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { Dialog } from '@/components/Dialog';
import { Tabs } from '@/components/Tabs';
import { useTranslation } from '@/i18n';
import { formatTokens, type OfficePerson } from '../officeTypes';
import { inviteBlock, type Foosball } from './foosball';
import { LEVELS, type Level } from './opponent';

const LEVEL_KEY = 'aibridge:officeFoosballLevel';

function readLevel(): Level {
  try {
    const kept = window.localStorage.getItem(LEVEL_KEY);
    return LEVELS.find(level => level === kept) ?? 'normal';
  } catch {
    return 'normal';
  }
}

interface Props {
  foosball: Foosball;
  /** Everyone in the office. */
  people: readonly OfficePerson[];
  me: string | null;
  /** The person the dialog was opened for, listed first. */
  person: string | null;
  /** The user's tokens to spend. */
  balance: number;
  locale: string;
  nameOf: (id: string) => string;
  /** Why the user cannot play now, or null when they can. */
  blocked: string | null;
  /** Buys a coin; resolves to why not, or null once it is bought. */
  onBuyCoin: () => Promise<string | null>;
  /** Starts a game against the computer, or calls `to`; resolves to why not, or null once it is on. */
  onPlay: (to: string | null, level: Level) => Promise<string | null>;
  onClose: () => void;
}

/** The foosball table before a game: the coins, the computer and its level, the people to call, the week's winners. */
export function FoosballDialog({ foosball, people, me, person, balance, locale, nameOf, blocked, onBuyCoin, onPlay, onClose }: Props) {
  const { t } = useTranslation('office');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [level, setLevel] = useState<Level>(readLevel);
  useEffect(() => {
    try {
      window.localStorage.setItem(LEVEL_KEY, level);
    } catch {
      // Private or full storage: the choice lasts until the page closes.
    }
  }, [level]);
  const price = formatTokens(foosball.coinPrice, locale);
  const poor = balance < foosball.coinPrice;
  const why = blocked ?? (foosball.coins === 0 ? t('foosball.refused.noCoin') : null);
  const others = people
    .filter(one => one.id !== me)
    .map(one => ({ one, block: inviteBlock(foosball, one) }))
    .sort((a, b) => Number(b.one.id === person) - Number(a.one.id === person)
      || Number(a.block !== null) - Number(b.block !== null)
      || a.one.name.localeCompare(b.one.name, locale));

  const ask = async (question: () => Promise<string | null>) => {
    setBusy(true);
    setError(null);
    try {
      setError(await question());
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog label={t('foosball.title')} onClose={onClose}
      className="flex w-full max-w-lg flex-col overflow-hidden rounded-[14px] border border-border-default bg-surface-raised shadow-lg">
      <header className="flex shrink-0 items-start gap-3 px-5 pb-3 pt-5">
        <span aria-hidden="true" className="grid h-9 w-9 shrink-0 place-items-center rounded-full bg-accent-primary-subtle text-accent-primary-hover">
          <TrophyIcon className="h-5 w-5" />
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="m-0 text-base font-semibold leading-snug text-text-primary">{t('foosball.title')}</h2>
          <p className="m-0 mt-0.5 text-xs text-text-tertiary">{t('foosball.subtitle')}</p>
        </div>
        <button type="button" className={ICON_BUTTON_CLASS} onClick={onClose} aria-label={t('foosball.close')} title={t('foosball.close')}>
          <XMarkIcon className="h-4 w-4" aria-hidden="true" />
        </button>
      </header>

      <div className="mx-5 mb-3 flex shrink-0 items-center gap-3 rounded-[10px] bg-surface-sunken px-3 py-2">
        <p className="m-0 min-w-0 flex-1 text-xs text-text-secondary">
          <span className="font-semibold text-text-primary">{t('music.coins', { count: foosball.coins })}</span>
          <span className="block text-caption">{t('music.balance', { tokens: formatTokens(balance, locale) })}</span>
          {foosball.keeper !== null && (
            <span className="block text-caption">
              {foosball.keeper === me
                ? t('foosball.shareYou', { percent: foosball.share })
                : t('foosball.share', { percent: foosball.share, name: nameOf(foosball.keeper) })}
            </span>
          )}
        </p>
        <Button
          variant={foosball.coins === 0 ? 'primary' : 'line'}
          size="md"
          disabled={busy || poor}
          title={poor ? t('music.notEnough', { price }) : undefined}
          onClick={() => void ask(onBuyCoin)}
        >
          {t('music.buyCoinFor', { price })}
        </Button>
      </div>
      {(error ?? blocked) && <p role="alert" className="m-0 mx-5 mb-3 text-xs text-state-error-fg">{error ?? blocked}</p>}

      <div className="min-h-0 flex-1 overflow-y-auto border-t border-border-subtle">
        <section className="space-y-2 px-5 py-4" aria-label={t('foosball.computer')}>
          <h3 className="m-0 text-sm font-semibold text-text-primary">{t('foosball.computer')}</h3>
          <div className="flex items-center gap-3">
            <Tabs
              items={LEVELS.map(id => ({ id, label: t(`foosball.levels.${id}`) }))}
              value={level}
              onSelect={setLevel}
              label={t('foosball.level')}
              look="segmented"
              size="sm"
              fill
              className="flex-1"
            />
            <Button variant={foosball.coins > 0 ? 'primary' : 'line'} size="md" disabled={busy || why !== null} title={why ?? undefined}
              onClick={() => void ask(() => onPlay(null, level))}>
              {t('foosball.play')}
            </Button>
          </div>
        </section>
        <section className="border-t border-border-subtle px-5 py-4" aria-label={t('foosball.people')}>
          <h3 className="m-0 text-sm font-semibold text-text-primary">{t('foosball.people')}</h3>
          <p className="m-0 mt-0.5 text-caption text-text-tertiary">{t('foosball.peopleHint')}</p>
          {others.length === 0 && <p className="m-0 mt-2 text-xs text-text-secondary">{t('foosball.nobody')}</p>}
          <ul className="m-0 -mx-2 mt-1 max-h-56 list-none overflow-y-auto p-0">
            {others.map(({ one, block }) => {
              const no = why ?? (block ? t(`foosball.block.${block}`, { name: one.name }) : null);
              return (
                <li key={one.id} className="flex items-center gap-3 rounded-[8px] px-2 py-1 hover:bg-surface-hover">
                  <span className={`min-w-0 flex-1 truncate text-sm ${block ? 'text-text-tertiary' : 'text-text-primary'}`}>{one.name}</span>
                  <Button variant={one.id === person && no === null ? 'primary' : 'line'} size="sm" disabled={busy || no !== null} title={no ?? undefined}
                    aria-label={t('foosball.inviteName', { name: one.name })}
                    onClick={() => void ask(() => onPlay(one.id, level))}>
                    {t('foosball.invite')}
                  </Button>
                </li>
              );
            })}
          </ul>
        </section>
        {foosball.wins.length > 0 && (
          <section className="border-t border-border-subtle px-5 py-4" aria-label={t('foosball.wins')}>
            <h3 className="m-0 text-sm font-semibold text-text-primary">{t('foosball.wins')}</h3>
            <ol className="m-0 mt-1 list-none space-y-0.5 p-0 text-xs text-text-secondary">
              {foosball.wins.map((row, i) => (
                <li key={row.id} className="flex gap-2">
                  <span className="w-4 shrink-0 tabular-nums text-text-tertiary">{i + 1}</span>
                  <span className={`min-w-0 flex-1 truncate ${row.id === me ? 'font-semibold text-text-primary' : ''}`}>{nameOf(row.id)}</span>
                  <span className="shrink-0 tabular-nums">{t('foosball.winCount', { count: row.wins })}</span>
                </li>
              ))}
            </ol>
          </section>
        )}
      </div>
    </Dialog>
  );
}
