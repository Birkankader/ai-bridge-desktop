import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * The built-in agent's idle compaction (Claude Code's `idleCompaction`): a long chat left alone for
 * about an hour is summarized before the provider's cache runs out. Each costs one summary request,
 * so a user can turn it off. Only the global file counts.
 */
export function IdleCompactionRow() {
  const { scope, scopeSettings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const enabled = scopeSettings[SettingKey.IDLE_COMPACTION] ?? DEFAULT_SETTINGS[SettingKey.IDLE_COMPACTION];

  return (
    <SettingRow
      label={t('general.idleCompaction.label')}
      description={scope === 'project' ? t('general.idleCompaction.globalOnly') : t('general.idleCompaction.description')}
    >
      <ToggleSwitch
        checked={enabled}
        disabled={scope === 'project'}
        onChange={(checked) => updateSetting(SettingKey.IDLE_COMPACTION, checked)}
        ariaLabel={t('general.idleCompaction.label')}
      />
    </SettingRow>
  );
}
