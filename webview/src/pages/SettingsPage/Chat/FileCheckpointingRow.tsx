import { SettingRow } from '../common';
import { SavedToggle } from '../common/SavedToggle';
import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import { SettingBadge, SettingBadgeVariant } from '@/components';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** Claude's native `fileCheckpointingEnabled`, which rewind needs. */
export function FileCheckpointingRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { scopeSettings, updateSetting } = useClaudeSettings();
  // Claude's schema defaults this one to `true`: an absent value means ON.
  const enabled = (scopeSettings.fileCheckpointingEnabled as boolean | undefined) ?? true;

  return (
    <SettingRow
      label={t('general.fileCheckpointing.label')}
      description={t('general.fileCheckpointing.description')}
      isOverridden={isOverridden('fileCheckpointingEnabled')}
      badge={
        <SettingBadge
          variant={SettingBadgeVariant.ClaudeNative}
          docHref="https://code.claude.com/docs/en/checkpointing"
        />
      }
    >
      <SavedToggle
        value={enabled}
        onSave={(checked) => updateSetting('fileCheckpointingEnabled', checked)}
        label={t('general.fileCheckpointing.label')}
      />
    </SettingRow>
  );
}
