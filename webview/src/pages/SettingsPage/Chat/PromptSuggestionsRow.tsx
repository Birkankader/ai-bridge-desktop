import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * The built-in agent's suggested next message (Claude Code's prompt suggestions). Each costs one
 * short request to the provider after a turn, so a user can turn them off. Only the global file
 * counts: a repository does not spend the user's quota.
 */
export function PromptSuggestionsRow() {
  const { scope, scopeSettings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const enabled = scopeSettings[SettingKey.PROMPT_SUGGESTION_ENABLED] ?? DEFAULT_SETTINGS[SettingKey.PROMPT_SUGGESTION_ENABLED];

  return (
    <SettingRow
      label={t('general.promptSuggestions.label')}
      description={scope === 'project' ? t('general.promptSuggestions.globalOnly') : t('general.promptSuggestions.description')}
    >
      <ToggleSwitch
        checked={enabled}
        disabled={scope === 'project'}
        onChange={(checked) => updateSetting(SettingKey.PROMPT_SUGGESTION_ENABLED, checked)}
        ariaLabel={t('general.promptSuggestions.label')}
      />
    </SettingRow>
  );
}
