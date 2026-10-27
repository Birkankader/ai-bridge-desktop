import { MessageColorRow } from './MessageColorRow';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

export function NavigatorColorRow() {
  const { t } = useTranslation('settings');
  return (
    <MessageColorRow
      settingKey={SettingKey.MESSAGE_NAVIGATOR_COLOR}
      label={t('appearance.messageColors.navigator.label')}
      description={t('appearance.messageColors.navigator.description')}
      defaultLabel={t('appearance.messageColors.sameAsMessages')}
    />
  );
}
