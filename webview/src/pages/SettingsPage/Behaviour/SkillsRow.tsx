import { useTranslation } from '@/i18n';
import { openTeams } from '@/utils/openTeams';
import { AppliesTo, SettingRow } from '../common';
import { OpenPageButton } from './OpenPageButton';

/**
 * The installed skills: the user's folders, plugin skills and the app's own. They are listed and
 * turned on or off on the Skills tab, so this is one row and the way there: one place, not two.
 */
export function SkillsRow() {
  const { t } = useTranslation('settings');
  return (
    <SettingRow label={t('skills.title')} description={t('skills.description')} badge={<AppliesTo agents="every" />}>
      <OpenPageButton label={t('skills.open')} onClick={() => openTeams({ tab: 'skills' })} />
    </SettingRow>
  );
}
