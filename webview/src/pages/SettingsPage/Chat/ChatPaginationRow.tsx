import { ScopedSwitch, SettingRow } from '../common';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/**
 * Toggles chat-history paging. On (default): the chat loads the latest page and
 * fetches older messages as you scroll up. Off: the whole conversation loads at
 * once (heavier for long sessions).
 */
export function ChatPaginationRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');

  return (
    <SettingRow
      label={t('general.chatPagination.label')}
      description={t('general.chatPagination.description')}
      isOverridden={isOverridden(SettingKey.CHAT_PAGINATION)}
    >
      <ScopedSwitch settingKey={SettingKey.CHAT_PAGINATION} label={t('general.chatPagination.label')} />
    </SettingRow>
  );
}
