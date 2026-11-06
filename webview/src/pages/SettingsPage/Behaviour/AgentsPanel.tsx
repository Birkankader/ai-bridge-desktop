import { useTranslation } from '@/i18n';
import { openTeams } from '@/utils/openTeams';
import { SettingSection } from '../common';

/**
 * The agents of the built-in agent: the user's files, plugin agents and the app's own. They are made,
 * edited and turned on or off on the Agents tab, so this is one sentence and the way there: one
 * editor, not two.
 */
export function AgentsPanel() {
  const { t } = useTranslation('settings');
  return (
    <SettingSection title={t('agents.title')} description={t('agents.description')}>
      <button
        type="button"
        onClick={() => openTeams({ tab: 'agents' })}
        className="rounded-md border border-border-default px-3 py-1 text-sm text-text-primary hover:bg-surface-hover"
      >
        {t('agents.open')}
      </button>
    </SettingSection>
  );
}
