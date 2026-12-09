import { PauseIcon, PlayIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import type { RoomMotion, StillReason } from './motion';

const STILL: Record<StillReason, string> = {
  lowResource: 'motion.stillLowResource',
  windowsAnimations: 'motion.stillWindows',
  reducedMotion: 'motion.stillSystem',
};

const MOVING: Record<StillReason, string> = {
  lowResource: 'motion.movingLowResource',
  windowsAnimations: 'motion.movingWindows',
  reducedMotion: 'motion.movingSystem',
};

/** Where the reason is changed, in the sentence's tooltip. */
const WHERE: Record<StillReason, string> = {
  lowResource: 'motion.whereLowResource',
  windowsAnimations: 'motion.whereWindows',
  reducedMotion: 'motion.whereSystem',
};

/**
 * A line over the room's top corner while something asks it to stand still: why, and **Play
 * anyway**; while it plays anyway, the same reason and **Keep still**. Nothing when nothing asks.
 */
export function MotionNote({ motion, onPlayAnyway }: { motion: RoomMotion; onPlayAnyway: (play: boolean) => void }) {
  const { t } = useTranslation('office');
  const { reason, playAnyway } = motion;
  if (!reason) return null;
  return (
    <div className="pointer-events-none absolute start-3 end-3 top-3 flex">
      <p className="pointer-events-auto m-0 flex min-w-0 items-center gap-2 rounded-full bg-surface-overlay/85 py-1 pe-1 ps-3 text-xs text-text-secondary shadow-token-sm backdrop-blur-sm">
        <span className="min-w-0" title={t(WHERE[reason])}>{t(playAnyway ? MOVING[reason] : STILL[reason])}</span>
        <Button
          variant={playAnyway ? 'quiet' : 'line'}
          size="sm"
          shape="pill"
          className="shrink-0"
          onClick={() => onPlayAnyway(!playAnyway)}
          title={playAnyway ? undefined : t('motion.playTitle')}
        >
          {playAnyway
            ? <PauseIcon className="h-3.5 w-3.5" aria-hidden="true" />
            : <PlayIcon className="h-3.5 w-3.5" aria-hidden="true" />}
          {t(playAnyway ? 'motion.stop' : 'motion.play')}
        </Button>
      </p>
    </div>
  );
}
