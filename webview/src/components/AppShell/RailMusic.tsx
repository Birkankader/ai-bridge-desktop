import { useEffect, useState } from 'react';
import { MusicalNoteIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { isRemotePage } from '@/config/environment';
import { useTranslation } from '@/i18n';
import { MusicSoundRow } from '@/pages/OfficePage/MusicSoundRow';
import { useOfficeMusic } from '@/pages/OfficePage/OfficeMusic';

/**
 * The song of the office's music box at the foot of the rail, while one plays: its name, which leads to the
 * Office page, and this computer's volume, so it can be turned down from any page. With the music
 * turned off it is gone from the next song on; the song it was turned off in keeps the way back. A paired
 * device, which plays only on its Office page, has none.
 */
export function RailMusic({ onOpenOffice }: { onOpenOffice: () => void }) {
  const { t } = useTranslation('office');
  const { now, sound, stalled, start, by } = useOfficeMusic();
  const [heard, setHeard] = useState<number | null>(null);
  const play = now?.play.id ?? null;
  useEffect(() => {
    if (play !== null && !sound.muted) setHeard(play);
  }, [play, sound.muted]);
  if (!now || isRemotePage() || (sound.muted && heard !== play)) return null;
  const { song } = now;
  const who = by === null ? t('music.byYou') : t('music.by', { name: by });
  return (
    <section
      data-rail-music
      aria-label={t('music.box')}
      className="shrink-0 space-y-1 rounded-[10px] border border-border-subtle bg-surface-raised px-1.5 py-1.5"
    >
      <button
        type="button"
        onClick={onOpenOffice}
        title={`${song.title} · ${song.artist} · ${who}`}
        className="flex w-full min-w-0 items-center gap-2 rounded-[6px] px-1.5 py-0.5 text-start hover:bg-surface-hover"
      >
        <MusicalNoteIcon className="h-4 w-4 shrink-0 text-accent-primary" aria-hidden="true" />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-label font-medium text-text-primary">{song.title}</span>
          <span className="block truncate text-caption text-text-tertiary">{song.artist} · {who}</span>
        </span>
      </button>
      {stalled && (
        <div role="status" className="flex items-center gap-2 px-1.5 text-caption text-text-secondary">
          <span className="min-w-0 flex-1">{t('music.stalled')}</span>
          <Button variant="line" size="sm" onClick={start}>{t('music.start')}</Button>
        </div>
      )}
      <MusicSoundRow />
    </section>
  );
}
