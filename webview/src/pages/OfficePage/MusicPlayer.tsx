import { useState } from 'react';
import { ArrowTopRightOnSquareIcon, MusicalNoteIcon, SpeakerWaveIcon, SpeakerXMarkIcon } from '@heroicons/react/24/outline';
import { getAdapter } from '@/adapters';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { useTranslation } from '@/i18n';
import { useMusicClock, useMusicSound, useMusicTurn } from './music';
import { playingAt, songOf, waitingAt, type MusicBox } from './room/music';
import { SongFrame, type SongTrouble } from './SongFrame';

interface Props {
  box: MusicBox;
  /** How far the office server's clock is ahead of this computer's, in milliseconds. */
  offset: number;
  /** The user's own person id, if they are in the room. */
  me: string | null;
  nameOf: (id: string) => string;
  /** Show the card, with its way to the box, while nothing plays too. */
  idle: boolean;
  /** Opens the box's list of songs. */
  onChoose: () => void;
}

/**
 * What the office's music box plays, in the side panel: the song, who put it on, and this computer's own
 * volume. The sound comes from YouTube's player, which is not shown. The card stays there whichever tab is
 * open, so a song goes on; turned off, the player is not loaded at all.
 */
export function MusicPlayer({ box, offset, me, nameOf, idle, onChoose }: Props) {
  const { t } = useTranslation('office');
  const now = useMusicClock(box.plays, offset);
  const [sound, setSound] = useMusicSound();
  const [trouble, setTrouble] = useState<{ play: number; what: SongTrouble } | null>(null);
  const play = playingAt(box.plays, now);
  const song = play ? songOf(box, play) : null;
  const wanted = play !== null && !sound.muted;
  const turn = useMusicTurn(wanted);
  const waiting = waitingAt(box.plays, now).length;
  if (!play || !song) {
    if (!idle) return null;
    return (
      <section aria-label={t('music.box')} className="flex items-center gap-2 text-xs text-text-secondary">
        <MusicalNoteIcon className="h-4 w-4 shrink-0 text-text-tertiary" aria-hidden="true" />
        <span className="min-w-0 flex-1">{t(waiting > 0 ? 'music.soon' : 'music.silent')}</span>
        <Button variant="line" size="sm" onClick={onChoose}>{t('music.play')}</Button>
      </section>
    );
  }
  const failed = trouble?.play === play.id ? trouble.what : null;
  const by = play.by === me ? t('music.byYou') : t('music.by', { name: nameOf(play.by) });
  const muteLabel = t(sound.muted ? 'music.unmute' : 'music.mute');
  return (
    <section aria-label={t('music.box')} className="space-y-2 rounded-[10px] border border-border-default bg-surface-base p-3">
      <div className="flex items-start gap-2">
        <MusicalNoteIcon className="mt-0.5 h-4 w-4 shrink-0 text-accent-primary" aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <p className="m-0 truncate text-xs font-semibold text-text-primary" title={song.title}>{song.title}</p>
          <p className="m-0 truncate text-caption text-text-secondary" title={`${song.artist} · ${by}`}>{song.artist} · {by}</p>
        </div>
        <Button variant="quiet" size="sm" onClick={onChoose}>
          {waiting > 0 ? t('music.queueCount', { count: waiting }) : t('music.play')}
        </Button>
      </div>
      {sound.muted ? null : failed ? (
        <div role="status" className="space-y-2 text-xs text-text-secondary">
          <p className="m-0">{t(`music.trouble.${failed}`)}</p>
          <Button
            variant="line"
            size="sm"
            onClick={() => void getAdapter().openUrl(`https://www.youtube.com/watch?v=${song.video}`)}
          >
            <ArrowTopRightOnSquareIcon className="h-4 w-4" aria-hidden="true" />{t('music.openYouTube')}
          </Button>
        </div>
      ) : turn ? (
        <SongFrame
          key={play.id}
          play={play}
          song={song}
          offset={offset}
          volume={sound.volume}
          title={t('music.playerLabel', { title: song.title, artist: song.artist })}
          onTrouble={what => setTrouble({ play: play.id, what })}
        />
      ) : (
        <p className="m-0 text-xs text-text-secondary">{t('music.otherWindow')}</p>
      )}
      <div className="flex items-center gap-2">
        <button
          type="button"
          className={ICON_BUTTON_CLASS}
          aria-label={muteLabel}
          title={muteLabel}
          onClick={() => setSound({ muted: !sound.muted })}
        >
          {sound.muted
            ? <SpeakerXMarkIcon className="h-4 w-4" aria-hidden="true" />
            : <SpeakerWaveIcon className="h-4 w-4" aria-hidden="true" />}
        </button>
        {sound.muted ? (
          <span className="text-xs text-text-secondary">{t('music.muted')}</span>
        ) : (
          <input
            type="range"
            min={0}
            max={100}
            step={5}
            value={sound.volume}
            onChange={event => setSound({ volume: Number(event.target.value) })}
            aria-label={t('music.volume')}
            title={t('music.volumeHint')}
            className="h-1 min-w-0 flex-1 cursor-pointer accent-accent-primary"
          />
        )}
      </div>
    </section>
  );
}
