import { ScopedSwitch, SettingRow } from '../common';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** Pauses rendering of hidden chats and skips offscreen layout. Off unless turned on. */
export function LowResourceRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');

  return (
    <SettingRow
      label={t('aibridge:performance.title')}
      description={t('aibridge:performance.description')}
      isOverridden={isOverridden(SettingKey.LOW_RESOURCE_MODE)}
    >
      <ScopedSwitch settingKey={SettingKey.LOW_RESOURCE_MODE} label={t('aibridge:performance.title')} />
    </SettingRow>
  );
}
