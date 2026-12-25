import type { MouseEvent } from 'react';
import { useNavigate } from 'react-router-dom';
import { PageHeader } from '@/components/AppShell/PageHeader';
import { useLedgerView } from '@/hooks/useLedgerView';
import { useTranslation } from '@/i18n';
import { Route, routeToPath, withWorkingDir, type TeamsAreaTab } from '@/router/routes';
import { mayLeave } from './leaveGuard';

const TABS: Array<{ id: TeamsAreaTab; route: Route }> = [
  { id: 'agents', route: Route.AGENTS },
  { id: 'skills', route: Route.SKILLS },
  { id: 'teams', route: Route.TEAMS },
];

/**
 * The area's own header row, the shell's PageHeader holding the tab row: Subagents, Skills and
 * Teams, links to their lists, the current one marked. Teams come last because a team is made of
 * the subagents of the first tab. Links, not tabs, because each is a page of its own; they wear the
 * app's tab look (`app-tabs--pills`). It draws no title: the page's body names the open tab in its
 * `h1`.
 */
export function TeamsHeader({ tab }: { tab: TeamsAreaTab }) {
  const { t } = useTranslation(['teams', 'shell']);
  const navigate = useNavigate();
  const ledger = useLedgerView();

  const go = (event: MouseEvent<HTMLAnchorElement>, route: Route) => {
    event.preventDefault();
    void mayLeave().then(ok => { if (ok) navigate(withWorkingDir(routeToPath(route))); });
  };

  return (
    // The Ledger view names the area in the row, in the words of the rail's row, as the Board does,
    // and the tabs are a track.
    <PageHeader back title={ledger ? t('shell:rail.teams') : undefined}>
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
