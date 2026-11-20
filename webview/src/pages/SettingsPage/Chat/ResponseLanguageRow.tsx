import { SettingRow } from '../common';
import { ResponseLanguageInput } from './ResponseLanguageInput';
import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import { SettingBadge, SettingBadgeVariant } from '@/components';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/**
 * Claude's response language, a free-text key in Claude's own settings.json.
 * Shows the value stored at the current scope (empty → the Türkçe placeholder:
 * with no value set, the core hands both agents Türkçe without writing it here);
 * clearing the input removes the key at this scope instead of writing a value.
 */
export function ResponseLanguageRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { scopeSettings, updateSetting } = useClaudeSettings();
  const value = (scopeSettings.language as string | undefined) ?? '';

  return (
    <SettingRow
      label={t('general.language.label')}
      description={t('general.language.description')}
      isOverridden={isOverridden('language')}
      badge={
        <SettingBadge
          variant={SettingBadgeVariant.ClaudeNative}
          docHref="https://code.claude.com/docs/en/settings#available-settings"
        />
      }
    >
      <ResponseLanguageInput value={value} onSave={(next) => updateSetting('language', next || null)} />
    </SettingRow>
  );
}
