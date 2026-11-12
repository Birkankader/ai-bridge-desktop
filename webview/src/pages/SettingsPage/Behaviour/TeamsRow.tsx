import { useTranslation } from '@/i18n';
import { openTeams } from '@/utils/openTeams';
import { SettingRow } from '../common';
import { OpenPageButton } from './OpenPageButton';

/**
 * Teams of the built-in agent. They are made, edited and started on the Teams page, so this is one
 * row and the way there: one editor, not two.
 */
export function TeamsRow() {
  const { t } = useTranslation('settings');
  return (
    <SettingRow label={t('teams.title')} description={t('teams.description')}>
      <OpenPageButton label={t('teams.open')} onClick={() => openTeams()} />
    </SettingRow>
  );
}
