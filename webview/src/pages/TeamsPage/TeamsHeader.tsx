import type { MouseEvent } from 'react';
import { useNavigate } from 'react-router-dom';
import { PageHeader } from '@/components/AppShell/PageHeader';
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
 * Skills, links to their lists, the current one marked. It draws no title: the page's body names
 * the open tab in its `h1`.
 */
export function TeamsHeader({ tab }: { tab: TeamsAreaTab }) {
  const { t } = useTranslation('teams');
  const navigate = useNavigate();

  const go = (event: MouseEvent<HTMLAnchorElement>, route: Route) => {
    event.preventDefault();
    void mayLeave().then(ok => { if (ok) navigate(withWorkingDir(routeToPath(route))); });
  };

  return (
    <PageHeader>
      <nav aria-label={t('tabs.label')} className="flex shrink-0 items-center gap-1">
        {TABS.map(item => {
          const current = item.id === tab;
          return (
            <a
              key={item.id}
              href={routeToPath(item.route)}
              aria-current={current ? 'page' : undefined}
              data-teams-tab={item.id}
              onClick={(event) => go(event, item.route)}
              className={`shrink-0 rounded-md px-2.5 py-1 text-body no-underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus ${current ? 'bg-surface-pressed font-semibold text-text-primary' : 'text-text-secondary hover:bg-surface-hover hover:text-text-primary'}`}
            >
              {t(`tabs.${item.id}`)}
            </a>
          );
        })}
      </nav>
    </PageHeader>
  );
}
