import { ScopedClaudeSwitch, SettingRow } from '../common';
import { SettingBadge, SettingBadgeVariant } from '@/components';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/**
 * Claude's native `respectGitignore`: whether the @ file picker skips ignored files. Unset means
 * Claude Code's own default, true.
 */
export function RespectGitignoreRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');

  return (
    <SettingRow
      label={t('general.respectGitignore.label')}
      description={t('general.respectGitignore.description')}
      isOverridden={isOverridden('respectGitignore')}
      badge={
        <SettingBadge
          variant={SettingBadgeVariant.ClaudeNative}
          docHref="https://code.claude.com/docs/en/settings#available-settings"
        />
      }
    >
      <ScopedClaudeSwitch settingKey="respectGitignore" label={t('general.respectGitignore.label')} />
    </SettingRow>
  );
}
