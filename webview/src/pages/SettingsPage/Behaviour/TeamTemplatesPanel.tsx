import { useTranslation } from '@/i18n';
import { openTeams } from '@/utils/openTeams';
import { SettingSection } from '../common';

/**
 * Teams of the built-in agent. They are made, edited and started on the Teams page, so this is one
 * sentence and the way there: one editor, not two.
 */
export function TeamTemplatesPanel() {
  const { t } = useTranslation('settings');
  return (
    <SettingSection title={t('teams.title')} description={t('teams.description')}>
      <button
        type="button"
        onClick={() => openTeams()}
        className="rounded-md border border-border-default px-3 py-1 text-sm text-text-primary hover:bg-surface-hover"
      >
        {t('teams.open')}
      </button>
    </SettingSection>
  );
}
