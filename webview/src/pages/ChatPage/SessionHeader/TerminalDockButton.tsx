import { CommandLineIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { togglePanel, usePanelOpen } from '@/pages/ChatPage/panels/panelState';

/** Toggles the user's own terminal panel at the foot of the chat. */
export function TerminalDockButton() {
  const { t } = useTranslation('chat');
  const open = usePanelOpen('terminal');
  const label = t('terminal.title');
  return (
    <button
      type="button"
      onClick={() => togglePanel('terminal')}
      aria-pressed={open}
      className={`p-1 rounded transition-colors hover:bg-surface-hover ${
        open ? 'text-text-link' : 'text-text-secondary hover:text-text-primary'
      }`}
      title={label}
      aria-label={label}
    >
      <CommandLineIcon className="w-5 h-5" />
    </button>
  );
}
