import { ScopedSwitch, SettingRow } from '../common';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** The column of dots that jumps to each of the user's messages. On by default. */
export function MessageNavigatorRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');

  return (
    <SettingRow
      label={t('appearance.messageNavigator.label')}
      description={t('appearance.messageNavigator.description')}
      isOverridden={isOverridden(SettingKey.MESSAGE_NAVIGATOR)}
    >
      <ScopedSwitch settingKey={SettingKey.MESSAGE_NAVIGATOR} label={t('appearance.messageNavigator.label')} />
    </SettingRow>
  );
}
