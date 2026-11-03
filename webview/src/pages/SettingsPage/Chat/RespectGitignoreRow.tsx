import { SettingRow } from '../common';
import { SavedToggle } from '../common/SavedToggle';
import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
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
  const { scopeSettings, updateSetting } = useClaudeSettings();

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
      <SavedToggle
        value={(scopeSettings.respectGitignore as boolean | undefined) ?? true}
        onSave={(checked) => updateSetting('respectGitignore', checked)}
        label={t('general.respectGitignore.label')}
      />
    </SettingRow>
  );
}
