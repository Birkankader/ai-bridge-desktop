import { useEffect } from 'react';
import { useNavigate } from 'react-router-dom';
import { Route, routeToPath, teamToPath, withWorkingDir } from '@/router/routes';
import { OPEN_TEAMS_EVENT, type OpenTeamsDetail } from '@/utils/openTeams';

/**
 * Turns the open-teams event into a route change. Mounted once at the app shell, the other half
 * of `openTeams()`. The window keeps its project and workspace in the query, so the chat behind
 * the page stays the one the rail shows.
 */
export function useTeamsNavigation(): void {
  const navigate = useNavigate();
  useEffect(() => {
    const open = (event: Event) => {
      const { teamId } = (event as CustomEvent<OpenTeamsDetail>).detail ?? {};
      navigate(withWorkingDir(teamId ? teamToPath(teamId) : routeToPath(Route.TEAMS)));
    };
    window.addEventListener(OPEN_TEAMS_EVENT, open);
    return () => window.removeEventListener(OPEN_TEAMS_EVENT, open);
  }, [navigate]);
}
