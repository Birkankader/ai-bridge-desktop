import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * The Windows sandbox of the built-in agent's commands. Off, a command runs with the user's own
 * file and network access and still needs its approval. Only the global file counts, so a
 * repository cannot turn it off.
 */
export function CommandSandboxRow() {
  const { scope, scopeSettings, settings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const enabled = scopeSettings[SettingKey.COMMAND_SANDBOX] ?? DEFAULT_SETTINGS[SettingKey.COMMAND_SANDBOX];
  const harness = scope === 'project'
    ? settings[SettingKey.HARNESS]
    : scopeSettings[SettingKey.HARNESS] ?? DEFAULT_SETTINGS[SettingKey.HARNESS];
  const description = harness !== 'native'
    ? t('general.commandSandbox.builtInOnly')
    : scope === 'project'
      ? t('native.computerUseGlobalOnly')
      : enabled
        ? t('general.commandSandbox.description')
        : t('general.commandSandbox.off');

  return (
    <SettingRow label={t('general.commandSandbox.label')} description={description}>
      <ToggleSwitch
        checked={enabled}
        disabled={harness !== 'native' || scope === 'project'}
        onChange={(checked) => updateSetting(SettingKey.COMMAND_SANDBOX, checked)}
        ariaLabel={t('general.commandSandbox.label')}
      />
    </SettingRow>
  );
}
