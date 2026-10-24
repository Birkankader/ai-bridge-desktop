import { SettingSection, SettingRow } from '../common';
import { SavedToggle } from '../common/SavedToggle';
import { ResponseLanguageInput } from './ResponseLanguageInput';
import { ChatPaginationRow } from './ChatPaginationRow';
import { FileSuggestionRow } from './FileSuggestionRow';
import { ComputerUseRow } from './ComputerUseRow';
import { WebToolsRow } from './WebToolsRow';
import { TextOnlyModelsRow } from './TextOnlyModelsRow';
import { SettingsDetails } from '../SettingsDetails';
import { useSettings } from '@/contexts/SettingsContext';
import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { SettingBadge, SettingBadgeVariant } from '@/components';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { isMac } from '@/config/environment';
import { useIsOverriddenByProject } from '@/utils/settingsScope';


// Interface-language options. Labels use the endonym (the language's own name)
// only, matching how the Claude Code docs present them. `value` is the stored
// setting mapped to a locale in languageMap.ts.
export function GeneralSettings() {
  const { scope } = useSettings();
  const { scope: claudeScope } = useClaudeSettings();
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  // An in-flight save belongs to the context where the edit was made. Remounting
  // also keeps its feedback/draft from appearing under a different scope.
  return <GeneralSettingsContent key={JSON.stringify([scope, claudeScope, workingDirectory])} />;
}

function GeneralSettingsContent() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  // uiLanguage / useCtrlEnterToSend / focusInputOnEditorContext live in the app
  // settings (they are NOT in Claude's official schema). `language` and
  // `respectGitignore` ARE official keys, so they are read from and written to
  // the native Claude settings — see backend settings-migration.ts.
  const { scopeSettings, updateSettingWithScope, scope } = useSettings();
  const updateSetting = <K extends keyof typeof scopeSettings>(key: K, value: NonNullable<typeof scopeSettings[K]>) =>
    updateSettingWithScope(key, value, scope, { throwOnError: true });
  const {
    scopeSettings: claudeScopeSettings,
    updateSetting: updateClaudeSetting,
  } = useClaudeSettings();

  // Claude's response language is a free-text field in Claude's own settings.json.
  // Show the value stored at the current scope (empty → English placeholder);
  // clearing the input removes the key at this scope (never overwrites on upgrade).
  const responseLanguage = (claudeScopeSettings.language as string | undefined) ?? '';

  const useCtrlEnterToSend = (scopeSettings.useCtrlEnterToSend as boolean | undefined) ?? false;
  // Label the send-modifier per platform: macOS uses Cmd (⌘), everything else Ctrl.
  // The handler accepts both (ctrlKey || metaKey); only the label needs to differ.
  const sendModifier = isMac() ? 'Cmd' : 'Ctrl';
  const respectGitignore = (claudeScopeSettings.respectGitignore as boolean | undefined) ?? false;
  // Claude's schema defaults this one to `true`, unlike the toggles around it —
  // an absent value means the feature is ON, so the fallback has to say so.
  const fileCheckpointingEnabled = (claudeScopeSettings.fileCheckpointingEnabled as boolean | undefined) ?? true;
  // Auto-resume default: the global default a session inherits.
  const autoResumeOnLimit = (scopeSettings.autoResumeOnLimit as boolean | undefined)
    ?? DEFAULT_SETTINGS[SettingKey.AUTO_RESUME_ON_LIMIT];

  return (
    <div>
      <h2 className="text-xl font-semibold text-text-primary mb-6">{t('nav.general')}</h2>

      <SettingSection title={t('office.messages')}>
        <SettingRow
          settingId="response-language"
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
          <ResponseLanguageInput value={responseLanguage}
            onSave={value => updateClaudeSetting('language', value || null)} />
        </SettingRow>

        <SettingRow
          settingId="send-key"
          label={t('general.useCtrlEnterToSend.label', { modifier: sendModifier })}
          description={t('general.useCtrlEnterToSend.description')}
          isOverridden={isOverridden(SettingKey.USE_CTRL_ENTER_TO_SEND)}
        >
          <SavedToggle
            value={useCtrlEnterToSend}
            onSave={(checked) => updateSetting(SettingKey.USE_CTRL_ENTER_TO_SEND, checked)}
            label={t('general.useCtrlEnterToSend.label', { modifier: sendModifier })}
          />
        </SettingRow>

      </SettingSection>
      <SettingsDetails id="chat" title={t('office.chatDetails')}>
      <SettingSection>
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
            value={respectGitignore}
            onSave={(checked) => updateClaudeSetting('respectGitignore', checked)}
            label={t('general.respectGitignore.label')}
          />
        </SettingRow>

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
            value={fileCheckpointingEnabled}
            onSave={(checked) => updateClaudeSetting('fileCheckpointingEnabled', checked)}
            label={t('general.fileCheckpointing.label')}
          />
        </SettingRow>

        <SettingRow
          settingId="auto-resume"
          label={t('general.autoResumeOnLimit.label')}
          description={t('general.autoResumeOnLimit.description')}
          isOverridden={isOverridden(SettingKey.AUTO_RESUME_ON_LIMIT)}
        >
          <SavedToggle
            value={autoResumeOnLimit}
            onSave={(checked) => updateSetting(SettingKey.AUTO_RESUME_ON_LIMIT, checked)}
            label={t('general.autoResumeOnLimit.label')}
          />
        </SettingRow>

        <ComputerUseRow />

        <WebToolsRow />

        <TextOnlyModelsRow />

        <FileSuggestionRow />



        <ChatPaginationRow />
        <SettingRow
          settingId="low-resource"
          label={t('aibridge:performance.title')}
          description={t('aibridge:performance.description')}
          isOverridden={isOverridden(SettingKey.LOW_RESOURCE_MODE)}
        >
          <SavedToggle value={scopeSettings[SettingKey.LOW_RESOURCE_MODE] ?? true}
            onSave={checked => updateSetting(SettingKey.LOW_RESOURCE_MODE, checked)}
            label={t('aibridge:performance.title')} />
        </SettingRow>

      </SettingSection>
      </SettingsDetails>


    </div>
  );
}
