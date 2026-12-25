import { SettingRow } from '../common';
import { ResponseLanguageInput } from './ResponseLanguageInput';
import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/**
 * The language of the replies, a free-text key in Claude's own settings.json that the built-in agent
 * reads as well, from the user's own file only: a project's value is for the other agents.
 * Shows the value stored at the current scope. An empty field shows what applies then: for one
 * project the value for all projects, else Türkçe, which the core hands both agents without writing
 * it here. Clearing the input removes the key at this scope instead of writing a value.
 */
export function ResponseLanguageRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const builtIn = useSettings().settings[SettingKey.HARNESS] === 'native';
  const { scope, settings, scopeSettings, updateSetting } = useClaudeSettings();
  const inProject = scope === 'project';

  return (
    <SettingRow
      label={t('general.language.label')}
      description={inProject && builtIn ? t('general.language.otherAgents') : t('general.language.description')}
      isOverridden={!builtIn && isOverridden('language')}
    >
      <ResponseLanguageInput
        value={scopeSettings.language ?? ''}
        inherited={inProject ? settings.language : undefined}
        onSave={(next) => updateSetting('language', next || null)}
      />
    </SettingRow>
  );
}
