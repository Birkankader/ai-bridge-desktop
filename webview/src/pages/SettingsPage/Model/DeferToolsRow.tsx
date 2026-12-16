import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * Whether a built-in chat's rarely used tools (the screen, child tasks, the canvas, each MCP
 * server...) wait until the agent loads them with `load_tools`, so every request is smaller. Only
 * the global file counts: a repository does not decide what the user's requests cost.
 */
export function DeferToolsRow() {
  const { scope, scopeSettings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const enabled = scopeSettings[SettingKey.DEFER_TOOLS] ?? DEFAULT_SETTINGS[SettingKey.DEFER_TOOLS];

  return (
    <SettingRow
      label={t('general.deferTools.label')}
      description={scope === 'project' ? t('general.deferTools.globalOnly') : t('general.deferTools.description')}
    >
      <ToggleSwitch
        checked={enabled}
        disabled={scope === 'project'}
        onChange={(checked) => updateSetting(SettingKey.DEFER_TOOLS, checked)}
        ariaLabel={t('general.deferTools.label')}
      />
    </SettingRow>
  );
}
