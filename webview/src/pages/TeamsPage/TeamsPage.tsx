import { useLocation } from 'react-router-dom';
import { UpdateBanner } from '@/components/AppUpdate/UpdateBanner';
import { useStaticDocumentTitle } from '@/hooks';
import { useTranslation } from '@/i18n';
import { parseAgentNameFromPath, parseSkillNameFromPath, parseTeamIdFromPath, pathToRoute, teamsAreaTab } from '@/router/routes';
import { AgentsTab } from './agents/AgentsTab';
import { SkillsTab } from './skills/SkillsTab';
import { TeamsHeader } from './TeamsHeader';
import { TeamsTab } from './TeamsTab';

/**
 * The Teams area, a page of the app shell like settings but not one: teams, agents and skills are
 * made and used here, not set up. One header with the tab row (Teams, Agents, Skills) over the
 * tab's list or one editor in it. Global: it opens with no project.
 */
export function TeamsPage() {
  const { t } = useTranslation('teams');
  const { pathname } = useLocation();
  const tab = teamsAreaTab(pathToRoute(pathname)) ?? 'teams';
  useStaticDocumentTitle(t(`tabs.${tab}`));
  const editing = Boolean(parseTeamIdFromPath(pathname) ?? parseAgentNameFromPath(pathname) ?? parseSkillNameFromPath(pathname));

  return (
    <div className="flex h-full flex-col bg-surface-base">
      <TeamsHeader tab={tab} />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <UpdateBanner />
        {/* A list uses a wide window for more columns of cards; an editor keeps the measure of a form. */}
        <div className={`mx-auto w-full space-y-4 px-4 py-5 ${editing ? 'max-w-3xl' : 'max-w-6xl'}`}>
          <h1 className="m-0 text-display font-semibold text-text-primary">{t(`tabs.${tab}`)}</h1>
          {tab === 'agents' ? <AgentsTab /> : tab === 'skills' ? <SkillsTab /> : <TeamsTab />}
        </div>
      </div>
    </div>
  );
}
