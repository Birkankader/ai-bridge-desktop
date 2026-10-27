import { SettingRow } from '../common';
import { SavedToggle } from '../common/SavedToggle';
import { useSaveSetting } from '../common/useSaveSetting';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** Pauses rendering of hidden chats and skips offscreen layout. On unless turned off. */
export function LowResourceRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { scopeSettings } = useSettings();
  const save = useSaveSetting();

  return (
    <SettingRow
      label={t('aibridge:performance.title')}
      description={t('aibridge:performance.description')}
      isOverridden={isOverridden(SettingKey.LOW_RESOURCE_MODE)}
    >
      <SavedToggle
        value={scopeSettings[SettingKey.LOW_RESOURCE_MODE] ?? true}
        onSave={(checked) => save(SettingKey.LOW_RESOURCE_MODE, checked)}
        label={t('aibridge:performance.title')}
      />
    </SettingRow>
  );
}
