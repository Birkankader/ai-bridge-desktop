import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/**
 * Experimental: hands the agent the bundled screenshot / mouse / keyboard MCP
 * server. Each action still goes through the agent's own permission flow.
 */
export function ComputerUseRow() {
  const isOverridden = useIsOverriddenByProject();
  const { scope, scopeSettings, settings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const enabled = scopeSettings[SettingKey.COMPUTER_USE] ?? DEFAULT_SETTINGS[SettingKey.COMPUTER_USE];
  // In project scope the project inherits the global harness unless it overrides it, and the
  // merged settings already resolve that. On the global tab only the global file is in view.
  const harness = scope === 'project'
    ? settings[SettingKey.HARNESS]
    : scopeSettings[SettingKey.HARNESS] ?? DEFAULT_SETTINGS[SettingKey.HARNESS];
  const native = harness === 'native';

  return (
    <SettingRow
      label={t('general.computerUse.label')}
      description={native ? t('native.cliOnlySetting') : t('general.computerUse.description')}
      isOverridden={isOverridden(SettingKey.COMPUTER_USE)}
    >
      <ToggleSwitch
        checked={enabled}
        disabled={native}
        onChange={(checked) => updateSetting(SettingKey.COMPUTER_USE, checked)}
        ariaLabel={t('general.computerUse.label')}
      />
    </SettingRow>
  );
}
