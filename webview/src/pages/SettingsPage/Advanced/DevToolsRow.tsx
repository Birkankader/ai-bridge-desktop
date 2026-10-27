import { SettingRow } from '../common';
import { getAdapter } from '@/adapters';
import { useSettings } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';

/**
 * An action, not a setting: the only way to reach the embedded browser's
 * DevTools. No key is bound to them, because F12 used to swallow the IDE's own
 * F12 shortcuts, Alt+F12 (WebStorm's terminal) included (#333).
 */
export function DevToolsRow() {
  const { t } = useTranslation('settings');
  const { ideAttached } = useSettings();

  return (
    <SettingRow
      label={t('ide.devTools.label')}
      description={ideAttached ? t('ide.devTools.description') : t('ide.devTools.unavailable')}
    >
      <button
        type="button"
        aria-label={t('ide.devTools.label')}
        disabled={!ideAttached}
        onClick={() => {
          getAdapter()
            .openDevTools()
            .catch((error) => console.error('[DevToolsRow] openDevTools failed', error));
        }}
        className="rounded-lg border border-border-default bg-surface-overlay px-3 py-1.5 text-sm text-text-primary transition-colors hover:bg-surface-hover disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:bg-surface-overlay"
      >
        {t('ide.devTools.action')}
      </button>
    </SettingRow>
  );
}
