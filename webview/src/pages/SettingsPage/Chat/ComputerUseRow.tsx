import { ScopedSwitch, SettingRow } from '../common';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/**
 * Experimental: hands the agent the bundled screenshot / mouse / keyboard MCP
 * server. Each action still goes through the agent's own permission flow.
 */
export function ComputerUseRow() {
  const isOverridden = useIsOverriddenByProject();
  const { scope, scopeSettings, settings } = useSettings();
  const { t } = useTranslation('settings');
  // The built-in agent reads this from the global file only, so a repository cannot turn it on. A
  // value the project holds is for the other agents, and here only to be taken back.
  const builtIn = settings[SettingKey.HARNESS] === 'native';
  const globalOnly = builtIn && scope === 'project';

  return (
    <SettingRow
      label={t('general.computerUse.label')}
      description={globalOnly ? t('native.computerUseGlobalOnly') : t('general.computerUse.description')}
      isOverridden={!builtIn && isOverridden(SettingKey.COMPUTER_USE)}
    >
      <ScopedSwitch
        settingKey={SettingKey.COMPUTER_USE}
        label={t('general.computerUse.label')}
        disabled={globalOnly && scopeSettings[SettingKey.COMPUTER_USE] === undefined}
      />
    </SettingRow>
  );
}
