import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** The column of dots that jumps to each of the user's messages. On by default. */
export function MessageNavigatorRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { scopeSettings, updateSetting } = useSettings();

  return (
    <SettingRow
      label={t('appearance.messageNavigator.label')}
      description={t('appearance.messageNavigator.description')}
      isOverridden={isOverridden(SettingKey.MESSAGE_NAVIGATOR)}
    >
      <ToggleSwitch
        checked={scopeSettings[SettingKey.MESSAGE_NAVIGATOR] !== false}
        onChange={(checked) => updateSetting(SettingKey.MESSAGE_NAVIGATOR, checked)}
        ariaLabel={t('appearance.messageNavigator.label')}
      />
    </SettingRow>
  );
}
