import { SettingRow } from '../common';
import { getAdapter } from '@/adapters';
import { useTranslation } from '@/i18n';

/**
 * An action, not a setting: the only way to reach the webview's DevTools. No key
 * is bound to it, so the chat never swallows a shortcut that belongs to the
 * operating system or the page (#333).
 */
export function DevToolsRow() {
  const { t } = useTranslation('settings');

  return (
    <SettingRow
      label={t('ide.devTools.label')}
      description={t('ide.devTools.description')}
    >
      <button
        type="button"
        aria-label={t('ide.devTools.label')}
        onClick={() => {
          getAdapter()
            .openDevTools()
            .catch((error) => console.error('[DevToolsRow] openDevTools failed', error));
        }}
        className="rounded-lg border border-border-default bg-surface-overlay px-3 py-1.5 text-sm text-text-primary transition-colors hover:bg-surface-hover"
      >
        {t('ide.devTools.action')}
      </button>
    </SettingRow>
  );
}
