import { ArrowDownTrayIcon } from '@heroicons/react/24/outline';
import { useSessionContext } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { requestChatExport } from '../exportChat';

/** Saves the chat on screen as Markdown. A chat with no id yet has nothing to save. */
export function ExportChatButton() {
  const { t } = useTranslation('chat');
  const { currentSessionId } = useSessionContext();
  const label = t('exportChat.action');
  return (
    <button
      type="button"
      data-no-window-drag
      disabled={!currentSessionId}
      onClick={requestChatExport}
      aria-label={label}
      title={label}
      className="rounded-md p-1.5 text-text-secondary hover:bg-surface-overlay hover:text-text-primary disabled:opacity-50"
    >
      <ArrowDownTrayIcon className="h-4 w-4" />
    </button>
  );
}
