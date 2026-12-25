import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * Lets the built-in agent ask the model to think less while it only works the screen. Read from the
 * global file, like the other computer-use choice beside it.
 */
export function ComputerUseLowEffortRow() {
  const { scope, scopeSettings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const enabled = scopeSettings[SettingKey.COMPUTER_USE_LOW_EFFORT] ?? DEFAULT_SETTINGS[SettingKey.COMPUTER_USE_LOW_EFFORT];
  const computerUse = scopeSettings[SettingKey.COMPUTER_USE] ?? DEFAULT_SETTINGS[SettingKey.COMPUTER_USE];
  const description = scope === 'project'
    ? t('native.computerUseGlobalOnly')
    : t('general.computerUseLowEffort.description');

  return (
    <SettingRow label={t('general.computerUseLowEffort.label')} description={description}>
      <ToggleSwitch
        checked={enabled}
        disabled={scope === 'project' || !computerUse}
        onChange={(checked) => updateSetting(SettingKey.COMPUTER_USE_LOW_EFFORT, checked)}
        ariaLabel={t('general.computerUseLowEffort.label')}
      />
    </SettingRow>
  );
}
