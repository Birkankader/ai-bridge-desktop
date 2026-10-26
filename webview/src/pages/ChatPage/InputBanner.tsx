import { XMarkIcon } from '@heroicons/react/24/outline';
import type { ReactNode } from 'react';
import { useTranslation } from '@/i18n';

interface Props {
  /** Notice text on the left. */
  message: ReactNode;
  /** Action area on the right (decline text, accept button, etc.). Hidden if absent. */
  actions?: ReactNode;
  /** X (close) callback. The close button is not shown if absent. */
  onClose?: () => void;
}

/**
 * The notice line shown right above the chat input (input banner). Distinct from the top banner (BannerArea) at the very top of the screen.
 * A general-purpose component of left text + right actions + an X close at the far right, used for notices such as the auto mode fallback.
 */
export function InputBanner(props: Props) {
  const { message, actions, onClose } = props;
  const { t } = useTranslation('chat');
  return (
    <div className="mb-2 flex items-center gap-2 rounded-lg border border-border-subtle bg-surface-raised px-3 py-2 text-[0.8461rem]">
      <div className="min-w-0 flex-1 text-text-primary">{message}</div>
      {actions && <div className="flex flex-shrink-0 items-center gap-2">{actions}</div>}
      {onClose && (
        <button
          type="button"
          onClick={onClose}
          aria-label={t('inputBanner.close')}
          className="flex-shrink-0 rounded p-0.5 text-text-tertiary hover:bg-state-info-bg transition-colors"
        >
          <XMarkIcon className="h-4 w-4" />
        </button>
      )}
    </div>
  );
}
