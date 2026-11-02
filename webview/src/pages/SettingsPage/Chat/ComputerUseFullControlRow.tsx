import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * Hands the computer to the built-in agent: computer use runs without an approval for each
 * action. Only the global file counts, so a repository cannot turn this on.
 */
export function ComputerUseFullControlRow() {
  const { scope, scopeSettings, settings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const enabled = scopeSettings[SettingKey.COMPUTER_USE_FULL_CONTROL] ?? DEFAULT_SETTINGS[SettingKey.COMPUTER_USE_FULL_CONTROL];
  const harness = scope === 'project'
    ? settings[SettingKey.HARNESS]
    : scopeSettings[SettingKey.HARNESS] ?? DEFAULT_SETTINGS[SettingKey.HARNESS];
  const computerUse = scopeSettings[SettingKey.COMPUTER_USE] ?? DEFAULT_SETTINGS[SettingKey.COMPUTER_USE];
  const description = harness !== 'native'
    ? t('general.computerUseFullControl.builtInOnly')
    : scope === 'project'
      ? t('native.computerUseGlobalOnly')
      : t('general.computerUseFullControl.description');

  return (
    <SettingRow label={t('general.computerUseFullControl.label')} description={description}>
      <ToggleSwitch
        checked={enabled}
        disabled={harness !== 'native' || scope === 'project' || !computerUse}
        onChange={(checked) => updateSetting(SettingKey.COMPUTER_USE_FULL_CONTROL, checked)}
        ariaLabel={t('general.computerUseFullControl.label')}
      />
    </SettingRow>
  );
}
