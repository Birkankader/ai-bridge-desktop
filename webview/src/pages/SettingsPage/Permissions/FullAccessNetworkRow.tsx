import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * Whether the built-in agent's sandboxed commands get the network when full access runs them
 * without a card. Off, they stay without it, as a command on a card does until its box is ticked.
 * It matters only while the Windows sandbox is on, and only the global file counts.
 */
export function FullAccessNetworkRow() {
  const { scope, scopeSettings, settings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const global = scope === 'project' ? settings : scopeSettings;
  const enabled = global[SettingKey.FULL_ACCESS_NETWORK] ?? DEFAULT_SETTINGS[SettingKey.FULL_ACCESS_NETWORK];
  const sandboxed = global[SettingKey.COMMAND_SANDBOX] ?? DEFAULT_SETTINGS[SettingKey.COMMAND_SANDBOX];
  const harness = scope === 'project'
    ? settings[SettingKey.HARNESS]
    : scopeSettings[SettingKey.HARNESS] ?? DEFAULT_SETTINGS[SettingKey.HARNESS];
  const description = harness !== 'native'
    ? t('general.commandSandbox.builtInOnly')
    : scope === 'project'
      ? t('native.computerUseGlobalOnly')
      : !sandboxed
        ? t('permissions.fullAccessNetwork.noSandbox')
        : enabled
          ? t('permissions.fullAccessNetwork.description')
          : t('permissions.fullAccessNetwork.off');

  return (
    <SettingRow label={t('permissions.fullAccessNetwork.label')} description={description}>
      <ToggleSwitch
        checked={enabled}
        disabled={harness !== 'native' || scope === 'project' || !sandboxed}
        onChange={(checked) => updateSetting(SettingKey.FULL_ACCESS_NETWORK, checked)}
        ariaLabel={t('permissions.fullAccessNetwork.label')}
      />
    </SettingRow>
  );
}
