import type { MouseEvent } from 'react';
import { useNavigate } from 'react-router-dom';
import { PageHeader } from '@/components/AppShell/PageHeader';
import { useLedgerView } from '@/hooks/useLedgerView';
import { useTranslation } from '@/i18n';
import { Route, routeToPath, withWorkingDir, type TeamsAreaTab } from '@/router/routes';
import { mayLeave } from './leaveGuard';

const TABS: Array<{ id: TeamsAreaTab; route: Route }> = [
  { id: 'teams', route: Route.TEAMS },
  { id: 'agents', route: Route.AGENTS },
  { id: 'skills', route: Route.SKILLS },
];

/**
 * The area's own header row, the shell's PageHeader holding the tab row: Teams, Agents and
 * Skills, links to their lists, the current one marked. Links, not tabs, because each is a page of
 * its own; they wear the app's tab look (`app-tabs--pills`). It draws no title: the page's body names
 * the open tab in its `h1`.
 */
export function TeamsHeader({ tab }: { tab: TeamsAreaTab }) {
  const { t } = useTranslation('teams');
  const navigate = useNavigate();
  const ledger = useLedgerView();

  const go = (event: MouseEvent<HTMLAnchorElement>, route: Route) => {
    event.preventDefault();
    void mayLeave().then(ok => { if (ok) navigate(withWorkingDir(routeToPath(route))); });
  };

  return (
    // The Ledger view names the area in the row, as the Board does, and the tabs are a track.
    <PageHeader back title={ledger ? t('tabs.teams') : undefined}>
      <nav aria-label={t('tabs.label')} className={`app-tabs ${ledger ? 'app-tabs--segmented' : 'app-tabs--pills'} shrink-0`}>
        {TABS.map(item => {
          const current = item.id === tab;
          return (
            <a
              key={item.id}
              href={routeToPath(item.route)}
              aria-current={current ? 'page' : undefined}
              data-teams-tab={item.id}
              onClick={(event) => go(event, item.route)}
              className="app-tab"
            >
              {t(`tabs.${item.id}`)}
            </a>
          );
        })}
      </nav>
    </PageHeader>
  );
}
