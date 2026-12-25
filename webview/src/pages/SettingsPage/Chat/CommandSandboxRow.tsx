import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * The Windows sandbox of the built-in agent's commands. Off, a command runs with the user's own
 * file and network access. Only the global file counts, so a repository cannot turn it off; a
 * built-in chat follows it whichever agent new chats start with.
 */
export function CommandSandboxRow() {
  const { scope, scopeSettings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const enabled = scopeSettings[SettingKey.COMMAND_SANDBOX] ?? DEFAULT_SETTINGS[SettingKey.COMMAND_SANDBOX];
  const description = scope === 'project'
    ? t('native.computerUseGlobalOnly')
    : enabled
      ? t('general.commandSandbox.description')
      : t('general.commandSandbox.off');

  return (
    <SettingRow label={t('general.commandSandbox.label')} description={description}>
      <ToggleSwitch
        checked={enabled}
        disabled={scope === 'project'}
        onChange={(checked) => updateSetting(SettingKey.COMMAND_SANDBOX, checked)}
        ariaLabel={t('general.commandSandbox.label')}
      />
    </SettingRow>
  );
}
