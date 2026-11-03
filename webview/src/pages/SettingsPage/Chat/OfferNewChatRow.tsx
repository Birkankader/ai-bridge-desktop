import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * Whether the built-in agent may ask to start a message that has nothing to do with its chat in a
 * new chat. Off, it never asks and the message stays where it was sent. Only the global file
 * counts, so a repository cannot change how the user is asked.
 */
export function OfferNewChatRow() {
  const { scope, scopeSettings, settings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const enabled = scopeSettings[SettingKey.OFFER_NEW_CHAT] ?? DEFAULT_SETTINGS[SettingKey.OFFER_NEW_CHAT];
  const harness = scope === 'project'
    ? settings[SettingKey.HARNESS]
    : scopeSettings[SettingKey.HARNESS] ?? DEFAULT_SETTINGS[SettingKey.HARNESS];
  const description = harness !== 'native'
    ? t('general.offerNewChat.builtInOnly')
    : scope === 'project'
      ? t('general.offerNewChat.globalOnly')
      : t('general.offerNewChat.description');

  return (
    <SettingRow label={t('general.offerNewChat.label')} description={description}>
      <ToggleSwitch
        checked={enabled}
        disabled={harness !== 'native' || scope === 'project'}
        onChange={(checked) => updateSetting(SettingKey.OFFER_NEW_CHAT, checked)}
        ariaLabel={t('general.offerNewChat.label')}
      />
    </SettingRow>
  );
}
