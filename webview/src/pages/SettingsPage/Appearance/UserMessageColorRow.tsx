import { MessageColorRow } from './MessageColorRow';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

export function UserMessageColorRow() {
  const { t } = useTranslation('settings');
  return (
    <MessageColorRow
      settingKey={SettingKey.USER_MESSAGE_COLOR}
      label={t('appearance.messageColors.userMessage.label')}
      description={t('appearance.messageColors.userMessage.description')}
      defaultLabel={t('appearance.messageColors.themeAccent')}
    />
  );
}
