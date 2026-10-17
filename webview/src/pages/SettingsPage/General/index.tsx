import { SettingSection, SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { ChatPaginationRow } from './ChatPaginationRow';
import { FileSuggestionRow } from './FileSuggestionRow';
import { ComputerUseRow } from './ComputerUseRow';
import { WebToolsRow } from './WebToolsRow';
import { TextOnlyModelsRow } from './TextOnlyModelsRow';
import { SettingsDetails } from '../SettingsDetails';
import { useSettings } from '@/contexts/SettingsContext';
import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import { SettingBadge, SettingBadgeVariant } from '@/components';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { isMac } from '@/config/environment';
import { useIsOverriddenByProject } from '@/utils/settingsScope';


// Interface-language options. Labels use the endonym (the language's own name)
// only, matching how the Claude Code docs present them. `value` is the stored
// setting mapped to a locale in languageMap.ts.
export function GeneralSettings() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  // uiLanguage / useCtrlEnterToSend / focusInputOnEditorContext live in the app
  // settings (they are NOT in Claude's official schema). `language` and
  // `respectGitignore` ARE official keys, so they are read from and written to
  // the native Claude settings — see backend settings-migration.ts.
  const { scopeSettings, updateSetting } = useSettings();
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
          <input
            type="text"
            value={responseLanguage}
            onChange={(e) => void updateClaudeSetting('language', e.target.value || null)}
            placeholder={t('general.language.placeholder')}
            aria-label={t('general.language.label')}
            className="w-48 bg-surface-overlay border border-border-default rounded-lg px-3 py-1.5 text-sm text-text-primary placeholder-text-tertiary"
          />
        </SettingRow>

        <SettingRow
          label={t('general.useCtrlEnterToSend.label', { modifier: sendModifier })}
          description={t('general.useCtrlEnterToSend.description')}
          isOverridden={isOverridden(SettingKey.USE_CTRL_ENTER_TO_SEND)}
        >
          <ToggleSwitch
            checked={useCtrlEnterToSend}
            onChange={(checked) => updateSetting(SettingKey.USE_CTRL_ENTER_TO_SEND, checked)}
            ariaLabel={t('general.useCtrlEnterToSend.label', { modifier: sendModifier })}
          />
        </SettingRow>

      </SettingSection>
      <SettingsDetails title={t('office.chatDetails')}>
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
          <ToggleSwitch
            checked={respectGitignore}
            onChange={(checked) => void updateClaudeSetting('respectGitignore', checked)}
            ariaLabel={t('general.respectGitignore.label')}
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
          <ToggleSwitch
            checked={fileCheckpointingEnabled}
            onChange={(checked) => void updateClaudeSetting('fileCheckpointingEnabled', checked)}
            ariaLabel={t('general.fileCheckpointing.label')}
          />
        </SettingRow>

        <SettingRow
          label={t('general.autoResumeOnLimit.label')}
          description={t('general.autoResumeOnLimit.description')}
          isOverridden={isOverridden(SettingKey.AUTO_RESUME_ON_LIMIT)}
        >
          <ToggleSwitch
            checked={autoResumeOnLimit}
            onChange={(checked) => updateSetting(SettingKey.AUTO_RESUME_ON_LIMIT, checked)}
            ariaLabel={t('general.autoResumeOnLimit.label')}
          />
        </SettingRow>

        <ComputerUseRow />

        <WebToolsRow />

        <TextOnlyModelsRow />

        <FileSuggestionRow />



        <ChatPaginationRow />
        <SettingRow
          label={t('aibridge:performance.title')}
          description={t('aibridge:performance.description')}
          isOverridden={isOverridden(SettingKey.LOW_RESOURCE_MODE)}
        >
          <ToggleSwitch checked={scopeSettings[SettingKey.LOW_RESOURCE_MODE] ?? true}
            onChange={checked => updateSetting(SettingKey.LOW_RESOURCE_MODE, checked)}
            ariaLabel={t('aibridge:performance.title')} />
        </SettingRow>

      </SettingSection>
      </SettingsDetails>


    </div>
  );
}
