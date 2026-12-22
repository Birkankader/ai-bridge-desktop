import { ArrowTopRightOnSquareIcon, MusicalNoteIcon } from '@heroicons/react/24/outline';
import { getAdapter } from '@/adapters';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import { MusicSoundRow } from './MusicSoundRow';
import { useOfficeMusic } from './OfficeMusic';

interface Props {
  /** Show the card, with its way to the box, while nothing plays too. */
  idle: boolean;
  /** Opens the box's list of songs. */
  onChoose: () => void;
}

/**
 * What the office's music box plays, in the Office page's side panel: the song, who put it on, why it
 * cannot be heard, and this computer's own volume. The sound itself is {@link OfficeMusicProvider}'s,
 * which plays on every page of the app.
 */
export function MusicPlayer({ idle, onChoose }: Props) {
  const { t } = useTranslation('office');
  const { now, waiting, sound, elsewhere, trouble, stalled, start, by } = useOfficeMusic();
  if (!now) {
    if (!idle) return null;
    return (
      <section aria-label={t('music.box')} className="flex items-center gap-2 text-xs text-text-secondary">
        <MusicalNoteIcon className="h-4 w-4 shrink-0 text-text-tertiary" aria-hidden="true" />
        <span className="min-w-0 flex-1">{t(waiting > 0 ? 'music.soon' : 'music.silent')}</span>
        <Button variant="line" size="sm" onClick={onChoose}>{t('music.play')}</Button>
      </section>
    );
  }
  const { song } = now;
  const who = by === null ? t('music.byYou') : t('music.by', { name: by });
  return (
    <section aria-label={t('music.box')} className="space-y-2 rounded-[10px] border border-border-default bg-surface-base p-3">
      <div className="flex items-start gap-2">
        <MusicalNoteIcon className="mt-0.5 h-4 w-4 shrink-0 text-accent-primary" aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <p className="m-0 truncate text-xs font-semibold text-text-primary" title={song.title}>{song.title}</p>
          <p className="m-0 truncate text-caption text-text-secondary" title={`${song.artist} · ${who}`}>{song.artist} · {who}</p>
        </div>
        <Button variant="quiet" size="sm" onClick={onChoose}>
          {waiting > 0 ? t('music.queueCount', { count: waiting }) : t('music.play')}
        </Button>
      </div>
      {sound.muted ? null : trouble ? (
        <div role="status" className="space-y-2 text-xs text-text-secondary">
          <p className="m-0">{t(`music.trouble.${trouble}`)}</p>
          <Button
            variant="line"
            size="sm"
            onClick={() => void getAdapter().openUrl(`https://www.youtube.com/watch?v=${song.video}`)}
          >
            <ArrowTopRightOnSquareIcon className="h-4 w-4" aria-hidden="true" />{t('music.openYouTube')}
          </Button>
        </div>
      ) : stalled ? (
        <div role="status" className="flex items-center gap-2 text-xs text-text-secondary">
          <span className="min-w-0 flex-1">{t('music.stalled')}</span>
          <Button variant="line" size="sm" onClick={start}>{t('music.start')}</Button>
        </div>
      ) : elsewhere ? (
        <p className="m-0 text-xs text-text-secondary">{t('music.otherWindow')}</p>
      ) : null}
      <MusicSoundRow />
    </section>
  );
}
