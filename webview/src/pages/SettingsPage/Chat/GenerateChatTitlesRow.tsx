import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * The built-in agent's generated chat titles. Each costs one short request to the provider, so a
 * user can turn them off. Only the global file counts: a repository does not spend the user's quota.
 */
export function GenerateChatTitlesRow() {
  const { scope, scopeSettings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const enabled = scopeSettings[SettingKey.GENERATE_CHAT_TITLES] ?? DEFAULT_SETTINGS[SettingKey.GENERATE_CHAT_TITLES];

  return (
    <SettingRow
      label={t('general.generateChatTitles.label')}
      description={scope === 'project' ? t('general.generateChatTitles.globalOnly') : t('general.generateChatTitles.description')}
    >
      <ToggleSwitch
        checked={enabled}
        disabled={scope === 'project'}
        onChange={(checked) => updateSetting(SettingKey.GENERATE_CHAT_TITLES, checked)}
        ariaLabel={t('general.generateChatTitles.label')}
      />
    </SettingRow>
  );
}
