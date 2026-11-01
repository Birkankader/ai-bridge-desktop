import { FolderIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { togglePanel, usePanelOpen } from '@/pages/ChatPage/panels/panelState';

/** Toggles the project file tree and its read-only viewer. */
export function FilesDockButton() {
  const { t } = useTranslation('chat');
  const open = usePanelOpen('files');
  const label = t('files.title');
  return (
    <button
      type="button"
      onClick={() => togglePanel('files')}
      aria-pressed={open}
      className={`p-1 rounded transition-colors hover:bg-surface-hover ${
        open ? 'text-text-link' : 'text-text-secondary hover:text-text-primary'
      }`}
      title={label}
      aria-label={label}
    >
      <FolderIcon className="w-5 h-5" />
    </button>
  );
}
