import { useLocation } from 'react-router-dom';
import { UpdateBanner } from '@/components/AppUpdate/UpdateBanner';
import { useStaticDocumentTitle } from '@/hooks';
import { useLedgerView } from '@/hooks/useLedgerView';
import { useTranslation } from '@/i18n';
import { parseAgentNameFromPath, parseSkillNameFromPath, parseTeamIdFromPath, pathToRoute, teamsAreaTab } from '@/router/routes';
import { AgentsTab } from './agents/AgentsTab';
import { SkillsTab } from './skills/SkillsTab';
import { TeamsHeader } from './TeamsHeader';
import { TeamsTab } from './TeamsTab';

/**
 * The Teams area, a page of the app shell like settings but not one: subagents, skills and teams are
 * made and used here, not set up. One header with the tab row (Subagents, Skills, Teams) over the
 * tab's list or one editor in it. Global: it opens with no project.
 */
export function TeamsPage() {
  const { t } = useTranslation('teams');
  const { pathname } = useLocation();
  const tab = teamsAreaTab(pathToRoute(pathname)) ?? 'agents';
  useStaticDocumentTitle(t(`tabs.${tab}`));
  const editing = Boolean(parseTeamIdFromPath(pathname) ?? parseAgentNameFromPath(pathname) ?? parseSkillNameFromPath(pathname));
  const ledger = useLedgerView();

  return (
    <div className="scene-through flex h-full flex-col bg-surface-base">
      <TeamsHeader tab={tab} />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <UpdateBanner />
        {/* A list uses a wide window for more columns of cards; an editor keeps the measure of a form. */}
        {/* The Ledger view: one sheet of 1060px with the margin's hairline; the header names the area. */}
        <div
          className={ledger ? 'ledger-sheet space-y-4' : `mx-auto w-full space-y-4 px-4 py-5 ${editing ? 'max-w-3xl' : 'max-w-6xl'}`}
          data-teams-sheet={ledger ? (editing ? 'editor' : 'list') : undefined}
        >
          <h1 className={ledger ? 'sr-only' : 'm-0 text-display font-semibold text-text-primary'}>{t(`tabs.${tab}`)}</h1>
          {tab === 'agents' ? <AgentsTab /> : tab === 'skills' ? <SkillsTab /> : <TeamsTab />}
        </div>
      </div>
    </div>
  );
}
