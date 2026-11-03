import { GlobeAltIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { togglePanel, usePanelOpen } from '@/pages/ChatPage/panels/panelState';

/** Toggles the browser preview's controls: the address, picking an element. */
export function PreviewDockButton() {
  const { t } = useTranslation('chat');
  const open = usePanelOpen('preview');
  const label = t('preview.title');
  return (
    <button
      type="button"
      onClick={() => togglePanel('preview')}
      aria-pressed={open}
      className={`p-1 rounded transition-colors hover:bg-surface-hover ${
        open ? 'text-text-link' : 'text-text-secondary hover:text-text-primary'
      }`}
      title={label}
      aria-label={label}
    >
      <GlobeAltIcon className="w-5 h-5" />
    </button>
  );
}
