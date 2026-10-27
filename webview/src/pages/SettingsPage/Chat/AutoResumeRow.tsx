import { SettingRow } from '../common';
import { SavedToggle } from '../common/SavedToggle';
import { useSaveSetting } from '../common/useSaveSetting';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** The default a new session starts with for resuming once a usage limit resets. */
export function AutoResumeRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { scopeSettings } = useSettings();
  const save = useSaveSetting();

  return (
    <SettingRow
      label={t('general.autoResumeOnLimit.label')}
      description={t('general.autoResumeOnLimit.description')}
      isOverridden={isOverridden(SettingKey.AUTO_RESUME_ON_LIMIT)}
    >
      <SavedToggle
        value={scopeSettings[SettingKey.AUTO_RESUME_ON_LIMIT] ?? DEFAULT_SETTINGS[SettingKey.AUTO_RESUME_ON_LIMIT]}
        onSave={(checked) => save(SettingKey.AUTO_RESUME_ON_LIMIT, checked)}
        label={t('general.autoResumeOnLimit.label')}
      />
    </SettingRow>
  );
}
