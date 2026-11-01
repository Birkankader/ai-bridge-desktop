import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/**
 * Experimental: hands the agent the bundled web page and shader MCP server,
 * which runs in a headless Chrome or Edge. Each call still goes through the
 * agent's own permission flow.
 */
export function WebToolsRow() {
  const isOverridden = useIsOverriddenByProject();
  const { scope, scopeSettings, settings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const enabled = scopeSettings[SettingKey.WEB_TOOLS] ?? DEFAULT_SETTINGS[SettingKey.WEB_TOOLS];
  // In project scope the project inherits the global harness unless it overrides it, and the
  // merged settings already resolve that. On the global tab only the global file is in view.
  const harness = scope === 'project'
    ? settings[SettingKey.HARNESS]
    : scopeSettings[SettingKey.HARNESS] ?? DEFAULT_SETTINGS[SettingKey.HARNESS];
  const native = harness === 'native';

  return (
    <SettingRow
      label={t('general.webTools.label')}
      description={native ? t('native.cliOnlySetting') : t('general.webTools.description')}
      isOverridden={isOverridden(SettingKey.WEB_TOOLS)}
    >
      <ToggleSwitch
        checked={enabled}
        disabled={native}
        onChange={(checked) => updateSetting(SettingKey.WEB_TOOLS, checked)}
        ariaLabel={t('general.webTools.label')}
      />
    </SettingRow>
  );
}
