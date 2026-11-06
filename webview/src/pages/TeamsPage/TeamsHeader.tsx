import type { MouseEvent } from 'react';
import { useNavigate } from 'react-router-dom';
import { RailToggleButton } from '@/components/AppShell/RailToggleButton';
import { WindowControls } from '@/components/AppShell/WindowControls';
import { useAppShellOrNull } from '@/components/AppShell/AppShellContext';
import { useTranslation } from '@/i18n';
import { Route, routeToPath, withWorkingDir, type TeamsAreaTab } from '@/router/routes';
import { mayLeave } from './leaveGuard';

const TABS: Array<{ id: TeamsAreaTab; route: Route }> = [
  { id: 'teams', route: Route.TEAMS },
  { id: 'agents', route: Route.AGENTS },
  { id: 'skills', route: Route.SKILLS },
];

/**
 * The area's own header row, as tall as the chat's shell header and the settings header, and
 * outside the scroller so the scrollbar never runs through the title bar. It holds the tab row:
 * Teams, Agents and Skills, links to their lists, the current one marked. While the rail is away the
 * toggle that brings it back sits at the inline start, where it is on every other page.
 */
export function TeamsHeader({ tab }: { tab: TeamsAreaTab }) {
  const { t } = useTranslation('teams');
  const navigate = useNavigate();
  const shell = useAppShellOrNull();
  const showToggle = shell !== null && (!shell.railVisible || shell.narrow);

  const go = (event: MouseEvent<HTMLAnchorElement>, route: Route) => {
    event.preventDefault();
    void mayLeave().then(ok => { if (ok) navigate(withWorkingDir(routeToPath(route))); });
  };

  return (
    <header data-window-drag className="flex h-[44px] shrink-0 items-center gap-2 border-b border-border-default bg-surface-sunken ps-2">
      {showToggle && <RailToggleButton />}
      <h1 className="sr-only">{t(`tabs.${tab}`)}</h1>
      <nav aria-label={t('tabs.label')} className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto ps-1">
        {TABS.map(item => {
          const current = item.id === tab;
          return (
            <a
              key={item.id}
              href={routeToPath(item.route)}
              aria-current={current ? 'page' : undefined}
              data-teams-tab={item.id}
              onClick={(event) => go(event, item.route)}
              className={`shrink-0 rounded-md px-2.5 py-1 text-sm no-underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus ${current ? 'bg-surface-pressed font-semibold text-text-primary' : 'text-text-secondary hover:bg-surface-hover hover:text-text-primary'}`}
            >
              {t(`tabs.${item.id}`)}
            </a>
          );
        })}
      </nav>
      <WindowControls />
    </header>
  );
}
