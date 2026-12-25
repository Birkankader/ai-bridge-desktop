import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * Hands the computer to the built-in agent: computer use runs without an approval for each
 * action. Only the global file counts, so a repository cannot turn this on; a built-in chat follows
 * it whichever agent new chats start with.
 */
export function ComputerUseFullControlRow() {
  const { scope, scopeSettings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const enabled = scopeSettings[SettingKey.COMPUTER_USE_FULL_CONTROL] ?? DEFAULT_SETTINGS[SettingKey.COMPUTER_USE_FULL_CONTROL];
  const computerUse = scopeSettings[SettingKey.COMPUTER_USE] ?? DEFAULT_SETTINGS[SettingKey.COMPUTER_USE];
  const description = scope === 'project'
    ? t('native.computerUseGlobalOnly')
    : t('general.computerUseFullControl.description');

  return (
    <SettingRow label={t('general.computerUseFullControl.label')} description={description}>
      <ToggleSwitch
        checked={enabled}
        disabled={scope === 'project' || !computerUse}
        onChange={(checked) => updateSetting(SettingKey.COMPUTER_USE_FULL_CONTROL, checked)}
        ariaLabel={t('general.computerUseFullControl.label')}
      />
    </SettingRow>
  );
}
