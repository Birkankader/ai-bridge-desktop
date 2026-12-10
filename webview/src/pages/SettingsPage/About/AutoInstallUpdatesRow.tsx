import { SettingRow } from '../common';
import { SavedToggle } from '../common/SavedToggle';
import { useSaveSetting } from '../common/useSaveSetting';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * Whether AI Bridge installs an update by itself once it has been idle for a quarter of an hour (nobody used a
 * window, nothing ran), restarts and opens the windows where they were. On unless turned off; while on, the core
 * also looks for a newer version every 4 hours.
 *
 * Global only (GLOBAL_ONLY_SETTING_KEYS), like the start-up check beside it: the row reads the effective value,
 * which a project cannot change, and every save goes to the global file.
 */
export function AutoInstallUpdatesRow() {
  const { t } = useTranslation('aibridge');
  const { settings } = useSettings();
  const save = useSaveSetting();

  return (
    <SettingRow
      label={t('updates.autoInstallLabel')}
      description={t('updates.autoInstallDescription')}
    >
      <SavedToggle
        value={settings[SettingKey.AUTO_INSTALL_UPDATES] ?? true}
        onSave={(checked) => save(SettingKey.AUTO_INSTALL_UPDATES, checked)}
        label={t('updates.autoInstallLabel')}
      />
    </SettingRow>
  );
}
