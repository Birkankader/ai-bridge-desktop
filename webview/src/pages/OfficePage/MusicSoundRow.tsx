import { SpeakerWaveIcon, SpeakerXMarkIcon } from '@heroicons/react/24/outline';
import { ICON_BUTTON_CLASS } from '@/components/Button';
import { useTranslation } from '@/i18n';
import { useOfficeMusic } from './OfficeMusic';

/** This computer's own volume of the office's music, and the switch that turns it off here. */
export function MusicSoundRow() {
  const { t } = useTranslation('office');
  const { sound, setSound } = useOfficeMusic();
  const muteLabel = t(sound.muted ? 'music.unmute' : 'music.mute');
  return (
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
  );
}
