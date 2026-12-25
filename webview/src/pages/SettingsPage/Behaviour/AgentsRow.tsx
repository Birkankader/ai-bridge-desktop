import { useTranslation } from '@/i18n';
import { openTeams } from '@/utils/openTeams';
import { AppliesTo, SettingRow } from '../common';
import { OpenPageButton } from './OpenPageButton';

/**
 * The subagents of the built-in agent: the user's files, plugin agents and the app's own. They are
 * made, edited and turned on or off on the Subagents tab, so this is one row and the way there: one
 * editor, not two.
 */
export function AgentsRow() {
  const { t } = useTranslation('settings');
  return (
    <SettingRow label={t('agents.title')} description={t('agents.description')} badge={<AppliesTo agents="builtIn" />}>
      <OpenPageButton label={t('agents.open')} onClick={() => openTeams({ tab: 'agents' })} />
    </SettingRow>
  );
}
