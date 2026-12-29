import { useTranslation } from '@/i18n';
import { toggleLastPanel, useOpenPanel, usePanelDock } from '@/pages/ChatPage/panels/panelState';

/**
 * Shows and hides the chat's panels (changes, terminal, files, browser preview) from the top bar: the
 * panel that was open last comes back, the changes the first time, on the side or at the bottom, wherever the window docks
 * them. The icon draws the dock it opens and is coloured while a panel is open.
 */
export function PanelsButton() {
  const { t } = useTranslation('chat');
  const open = useOpenPanel() !== null;
  const side = usePanelDock() === 'right';
  const label = t('panels.toggle');
  return (
    <button
      type="button"
      onClick={toggleLastPanel}
      aria-pressed={open}
      data-panels-button
      className={`p-1 rounded transition-colors hover:bg-surface-hover ${open ? 'text-text-link' : 'text-text-secondary hover:text-text-primary'}`}
      title={label}
      aria-label={label}
    >
      <svg aria-hidden="true" width="20" height="20" viewBox="0 0 20 20" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round">
        <rect x="2.75" y="3.75" width="14.5" height="12.5" rx="2" />
        {side ? <path d="M12.25 3.75v12.5" /> : <path d="M2.75 11.75h14.5" />}
      </svg>
    </button>
  );
}
