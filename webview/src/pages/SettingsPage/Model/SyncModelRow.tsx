import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';
import { HARNESS_LABELS, isAcpHarness } from '@/shared';

/** Whether a model switch in a chat also becomes Claude Code's default, like the CLI's /model. */
export function SyncModelRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { settings, updateSetting } = useSettings();
  const harness = settings[SettingKey.HARNESS];

  return (
    <SettingRow
      label={t('cli.model.syncToDefault.label')}
      description={isAcpHarness(harness)
        ? t('cli.model.claudeOnly', { harness: HARNESS_LABELS[harness] })
        : t('cli.model.syncToDefault.description')}
      isOverridden={isOverridden(SettingKey.SYNC_MODEL_TO_DEFAULT)}
    >
      <ToggleSwitch
        checked={settings[SettingKey.SYNC_MODEL_TO_DEFAULT]}
        disabled={isAcpHarness(harness)}
        onChange={(checked) => updateSetting(SettingKey.SYNC_MODEL_TO_DEFAULT, checked)}
        ariaLabel={t('cli.model.syncToDefault.label')}
      />
    </SettingRow>
  );
}
