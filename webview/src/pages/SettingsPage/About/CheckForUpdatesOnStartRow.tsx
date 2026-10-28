import { SettingRow } from '../common';
import { SavedToggle } from '../common/SavedToggle';
import { useSaveSetting } from '../common/useSaveSetting';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * Whether AI Bridge looks for a newer version once, shortly after it starts. On unless turned off.
 *
 * It exists in the global scope only (GLOBAL_ONLY_SETTING_KEYS): it is decided at the start, before
 * any project is open. So the row reads the effective value, which a project cannot change, and
 * every save goes to the global file whatever scope the settings were last switched to. It sits on a
 * page without the scope tabs, so there is no project tab to make it read-only on.
 */
export function CheckForUpdatesOnStartRow() {
  const { t } = useTranslation('aibridge');
  const { settings } = useSettings();
  const save = useSaveSetting();

  return (
    <SettingRow
      label={t('updates.checkOnStartLabel')}
      description={t('updates.checkOnStartDescription')}
    >
      <SavedToggle
        value={settings[SettingKey.CHECK_FOR_UPDATES_ON_START] ?? true}
        onSave={(checked) => save(SettingKey.CHECK_FOR_UPDATES_ON_START, checked)}
        label={t('updates.checkOnStartLabel')}
      />
    </SettingRow>
  );
}
