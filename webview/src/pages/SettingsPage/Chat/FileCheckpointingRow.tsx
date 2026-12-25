import { ScopedClaudeSwitch, SettingRow } from '../common';
import { SettingBadge, SettingBadgeVariant } from '@/components';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** Claude's native `fileCheckpointingEnabled`, which rewind needs. */
export function FileCheckpointingRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');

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
      <ScopedClaudeSwitch settingKey="fileCheckpointingEnabled" label={t('general.fileCheckpointing.label')} />
    </SettingRow>
  );
}
