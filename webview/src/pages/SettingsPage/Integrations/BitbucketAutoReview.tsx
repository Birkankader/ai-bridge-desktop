import { useAtlassianConnections } from '@/hooks/useAtlassianConnections';
import { useSetAutoReview } from '@/pages/BoardPage/useReviews';
import { useTranslation } from '@/i18n';
import { SettingRow } from '../common';
import { SavedToggle } from '../common/SavedToggle';

/**
 * Whether the app reviews pull requests by itself: the switch of the Board's Pull requests tab.
 * It is here too because the token saved above it is what starts those reviews. The core saves it
 * with the server's address, so there is no switch before there is an address.
 */
export function BitbucketAutoReview() {
  const { t } = useTranslation('settings');
  const server = useAtlassianConnections().data?.bitbucket;
  const save = useSetAutoReview();
  if (!server?.url) return null;
  const label = t('integrations.autoReview');
  return (
    <SettingRow label={label} description={t('integrations.autoReviewDescription')}>
      <SavedToggle label={label} value={server.autoReview !== false} onSave={save} />
    </SettingRow>
  );
}
