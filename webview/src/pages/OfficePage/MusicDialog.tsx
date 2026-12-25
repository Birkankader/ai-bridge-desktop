import { useState } from 'react';
import { MusicalNoteIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { Dialog } from '@/components/Dialog';
import { useTranslation } from '@/i18n';
import { useMusicClock } from './music';
import { formatTokens } from './officeTypes';
import { playingAt, songLength, songOf, waitingAt, type MusicBox, type Play, type Song } from './room/music';

interface Props {
  box: MusicBox;
  offset: number;
  /** The user's tokens to spend. */
  balance: number;
  me: string | null;
  nameOf: (id: string) => string;
  locale: string;
  /** Why the user cannot use the box now, or null when they can. */
  blocked: string | null;
  /** Buys a coin; resolves to why not, or null once it is bought. */
  onBuyCoin: () => Promise<string | null>;
  /** Puts a song on for a coin; resolves to why not, or null once it is on. */
  onPlay: (song: Song) => Promise<string | null>;
  onClose: () => void;
}

/** The music box opened: the coins the user has, what plays and waits, and the songs to choose from. */
export function MusicDialog({ box, offset, balance, me, nameOf, locale, blocked, onBuyCoin, onPlay, onClose }: Props) {
  const { t } = useTranslation('office');
  const now = useMusicClock(box.plays, offset);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const price = formatTokens(box.coinPrice, locale);
  const poor = balance < box.coinPrice;
  const playing = playingAt(box.plays, now);
  const waiting = waitingAt(box.plays, now);

  const ask = async (question: () => Promise<string | null>): Promise<boolean> => {
    setBusy(true);
    setError(null);
    try {
      const refused = await question();
      setError(refused);
      return refused === null;
    } finally {
      setBusy(false);
    }
  };
  const row = (play: Play, first: boolean) => {
    const song = songOf(box, play);
    if (!song) return null;
    const by = play.by === me ? t('music.byYou') : t('music.by', { name: nameOf(play.by) });
    return (
      <li key={play.id} className="flex items-baseline gap-2 text-xs">
        <span className="w-14 shrink-0 text-caption text-text-tertiary">{t(first ? 'music.now' : 'music.next')}</span>
        <span className="min-w-0 flex-1 truncate text-text-primary">{song.title} · {song.artist}</span>
        <span className="max-w-[40%] shrink-0 truncate text-caption text-text-secondary">{by}</span>
      </li>
    );
  };

  return (
    <Dialog
      label={t('music.box')}
      onClose={onClose}
      className="flex w-full max-w-lg flex-col overflow-hidden rounded-[14px] border border-border-default bg-surface-raised shadow-lg"
    >
      <header className="flex shrink-0 items-start gap-3 px-5 pb-3 pt-5">
        <span aria-hidden="true" className="grid h-9 w-9 shrink-0 place-items-center rounded-full bg-accent-primary-subtle text-accent-primary-hover">
          <MusicalNoteIcon className="h-5 w-5" />
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="m-0 text-base font-semibold leading-snug text-text-primary">{t('music.box')}</h2>
          <p className="m-0 mt-0.5 text-xs text-text-tertiary">{t('music.subtitle')}</p>
        </div>
        <button type="button" className={ICON_BUTTON_CLASS} onClick={onClose} aria-label={t('music.close')} title={t('music.close')}>
          <XMarkIcon className="h-4 w-4" aria-hidden="true" />
        </button>
      </header>

      <div className="mx-5 mb-3 flex shrink-0 items-center gap-3 rounded-[10px] bg-surface-sunken px-3 py-2">
        <p className="m-0 min-w-0 flex-1 text-xs text-text-secondary">
          <span className="font-semibold text-text-primary">{t('music.coins', { count: box.coins })}</span>
          <span className="block text-caption">{t('music.balance', { tokens: formatTokens(balance, locale) })}</span>
          {box.coinWas !== undefined && (
            <span className="block text-caption font-medium text-text-primary">{t('music.coinWas', { was: formatTokens(box.coinWas, locale), price })}</span>
          )}
        </p>
        <Button
          variant={box.coins === 0 ? 'primary' : 'line'}
          size="md"
          disabled={busy || blocked !== null || poor}
          title={blocked ?? (poor ? t('music.notEnough', { price }) : undefined)}
          onClick={() => void ask(onBuyCoin)}
        >
          {t('music.buyCoinFor', { price })}
        </Button>
      </div>

      {(playing || waiting.length > 0) && (
        <ul aria-label={t('music.queue')} className="m-0 mx-5 mb-3 list-none space-y-1 p-0">
          {playing && row(playing, true)}
          {waiting.map(play => row(play, false))}
        </ul>
      )}
      {(error ?? blocked) && <p role="alert" className="m-0 mx-5 mb-3 text-xs text-state-error-fg">{error ?? blocked}</p>}

      {box.songs.length === 0 && (
        <p className="m-0 border-t border-border-subtle px-5 py-4 text-xs text-text-secondary">{t('music.empty')}</p>
      )}
      <ul aria-label={t('music.songs')} className="m-0 min-h-0 flex-1 list-none overflow-y-auto border-t border-border-subtle p-2">
        {box.songs.map(song => {
          const on = box.plays.some(play => play.song === song.id && (play === playing || waiting.includes(play)));
          const why = blocked ?? (on ? t('music.refused.songWaiting') : box.coins === 0 ? t('music.refused.noCoin') : null);
          return (
            <li key={song.id} className="flex items-center gap-3 rounded-[8px] px-3 py-1.5 hover:bg-surface-hover">
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm text-text-primary">{song.title}</span>
                <span className="block truncate text-caption text-text-secondary">{song.artist}</span>
              </span>
              <span className="shrink-0 text-caption tabular-nums text-text-tertiary">{songLength(song.seconds)}</span>
              <Button
                variant="line"
                size="sm"
                disabled={busy || why !== null}
                title={why ?? undefined}
                aria-label={t('music.playSong', { title: song.title })}
                onClick={() => void ask(() => onPlay(song)).then(on => { if (on) onClose(); })}
              >
                {t('music.playOne')}
              </Button>
            </li>
          );
        })}
      </ul>
    </Dialog>
  );
}
