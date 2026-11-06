import { useTranslation } from '@/i18n';
import { openTeams } from '@/utils/openTeams';
import { SettingSection } from '../common';

/**
 * The installed skills: the user's folders, plugin skills and the app's own. They are listed and
 * turned on or off on the Skills tab, so this is one sentence and the way there: one place, not two.
 */
export function SkillsPanel() {
  const { t } = useTranslation('settings');
  return (
    <SettingSection title={t('skills.title')} description={t('skills.description')}>
      <button
        type="button"
        onClick={() => openTeams({ tab: 'skills' })}
        className="rounded-md border border-border-default px-3 py-1 text-sm text-text-primary hover:bg-surface-hover"
      >
        {t('skills.open')}
      </button>
    </SettingSection>
  );
}
