import { MicrophoneIcon, StopIcon } from '@heroicons/react/20/solid';
import { useTranslation } from '@/i18n';
import { Tooltip } from '@/components/Tooltip';
import type { DictationState } from './useDictation';

interface Props {
  state: DictationState;
  level: number;
  disabled?: boolean;
  onToggle: () => void;
}

/**
 * The composer's microphone. A tap starts listening and it stays on: the words of each phrase go into
 * the box as the speaker pauses, until the next tap. While listening three bars rise with the voice,
 * so a muted microphone or the wrong input shows before any text is missing; after the last tap the
 * button waits for the words still on their way.
 */
export function DictationButton({ state, level, disabled, onToggle }: Props) {
  const { t } = useTranslation('chat');
  const label = state === 'listening'
    ? t('chatInput.dictation.stop')
    : state === 'transcribing' ? t('chatInput.dictation.transcribing') : t('chatInput.dictation.start');
  const bars = [0.55, 1, 0.75].map(weight => Math.max(0.2, Math.min(1, level * weight * 1.6)));
  return (
    <Tooltip content={state === 'idle' ? t('chatInput.dictation.hint') : label} placement="top">
      <button
        type="button"
        className={`workbench-composer-control ${state === 'listening' ? 'text-state-error-fg' : ''}`}
        disabled={disabled || state === 'transcribing'}
        onMouseDown={event => event.preventDefault()}
        onClick={onToggle}
        aria-label={label}
        aria-pressed={state === 'listening'}
        data-dictation-state={state}
      >
        {state === 'listening' ? (
          <span className="flex items-center gap-1" aria-hidden="true">
            <StopIcon className="h-3.5 w-3.5 shrink-0" />
            <span className="flex h-3.5 items-end gap-[2px]">
              {bars.map((height, index) => (
                <svg key={index} className="w-[3px] h-3.5" viewBox="0 0 3 14" preserveAspectRatio="none">
                  <rect x="0" y={14 - height * 14} width="3" height={height * 14} rx="1.5" fill="currentColor" />
                </svg>
              ))}
            </span>
          </span>
        ) : state === 'transcribing' ? (
          <svg className="h-4 w-4 animate-spin" viewBox="0 0 24 24" fill="none" aria-hidden="true">
            <circle cx="12" cy="12" r="9" stroke="currentColor" strokeOpacity="0.25" strokeWidth="3" />
            <path d="M21 12a9 9 0 0 0-9-9" stroke="currentColor" strokeWidth="3" strokeLinecap="round" />
          </svg>
        ) : (
          <MicrophoneIcon className="h-4 w-4 shrink-0" aria-hidden="true" />
        )}
      </button>
    </Tooltip>
  );
}
