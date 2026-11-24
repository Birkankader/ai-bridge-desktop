import { useTranslation } from '@/i18n';

interface Props {
  isActive: boolean;
  disabled: boolean;
  hasValue: boolean;
  onSubmit: () => void;
  onStop?: () => void;
  /** What Stop stops, when it is more than the reply (a built-in chat's children). */
  stopLabel?: string;
}

/**
 * The composer's send and stop controls (the attach button sits at the start of
 * the bottom row, beside the chips).
 *
 * Send is pine, whatever the permission mode: the mode is named by its chip and,
 * for the loose ones, by the composer's border. Stop is solid ink, as on board
 * 2A. While a reply runs, a draft with text shows both, so it can be queued.
 */
export function ActionButtons(props: Props) {
  const { isActive, disabled, hasValue, onSubmit, onStop } = props;
  const { t } = useTranslation('chat');
  const stopLabel = props.stopLabel ?? t('chatInput.actionButtons.stopGenerating');
  const sendLabel = t(isActive ? 'chatInput.actionButtons.queue' : 'chatInput.actionButtons.sendMessage');

  return (
    <div className="flex items-center gap-1.5">
      {isActive && onStop && (
        <button
          type="button"
          onClick={onStop}
          className="workbench-send flex h-8 w-8 items-center justify-center rounded-[10px] bg-text-primary text-surface-base transition-opacity hover:opacity-85"
          title={stopLabel}
          aria-label={stopLabel}
        >
          <svg className="h-3 w-3" viewBox="0 0 12 12" fill="currentColor" aria-hidden="true">
            <rect x="1.5" y="1.5" width="9" height="9" rx="1.5" />
          </svg>
        </button>
      )}
      {(!isActive || hasValue) && (
        <button
          type="button"
          onClick={onSubmit}
          disabled={disabled || !hasValue}
          className={`
            flex items-center justify-center rounded-[10px] transition-colors
            ${isActive ? 'workbench-queue' : 'workbench-send h-8 w-8 bg-accent-primary text-accent-primary-fg hover:bg-accent-primary-hover'}
            ${disabled || !hasValue
              ? 'opacity-40 cursor-not-allowed'
              : 'opacity-100'
            }
          `}
          title={sendLabel}
          aria-label={sendLabel}
        >
          {isActive ? sendLabel : <svg className="h-[18px] w-[18px]" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <path d="M12 19V5" />
            <path d="M5 12l7-7 7 7" />
          </svg>}
        </button>
      )}
    </div>
  );
}
