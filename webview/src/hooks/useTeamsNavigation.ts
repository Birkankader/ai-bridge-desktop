import { useEffect } from 'react';
import { useNavigate } from 'react-router-dom';
import { Route, agentToPath, routeToPath, skillToPath, teamToPath, withWorkingDir } from '@/router/routes';
import { OPEN_TEAMS_EVENT, type OpenTeamsDetail } from '@/utils/openTeams';

/** What the Agents tab reads from the location's state: open the editor of a new agent. */
export interface AgentsLocationState {
  newAgent?: boolean;
}

/** What the Skills tab reads from the location's state: open the editor of a new skill. */
export interface SkillsLocationState {
  newSkill?: boolean;
}

/** The location state a request to open the Teams area carries: a new agent's or a new skill's editor. */
function stateOf(detail: OpenTeamsDetail): AgentsLocationState | SkillsLocationState | undefined {
  if (detail.tab === 'agents' && detail.newAgent && !detail.agent) return { newAgent: true };
  if (detail.tab === 'skills' && detail.newSkill && !detail.skill) return { newSkill: true };
  return undefined;
}

/** The path a request to open the Teams area names. */
export function teamsAreaPath(detail: OpenTeamsDetail): string {
  switch (detail.tab) {
    case 'agents':
      return detail.agent ? agentToPath(detail.agent) : routeToPath(Route.AGENTS);
    case 'skills':
      return detail.skill ? skillToPath(detail.skill) : routeToPath(Route.SKILLS);
    default:
      return detail.teamId ? teamToPath(detail.teamId) : routeToPath(Route.TEAMS);
  }
}

/**
 * Turns the open-teams event into a route change. Mounted once at the app shell, the other half
 * of `openTeams()`. The window keeps its project and workspace in the query, so the chat behind
 * the page stays the one the rail shows.
 */
export function useTeamsNavigation(): void {
  const navigate = useNavigate();
  useEffect(() => {
    const open = (event: Event) => {
      const detail = (event as CustomEvent<OpenTeamsDetail>).detail ?? {};
      const state = stateOf(detail);
      navigate(withWorkingDir(teamsAreaPath(detail)), state ? { state } : undefined);
    };
    window.addEventListener(OPEN_TEAMS_EVENT, open);
    return () => window.removeEventListener(OPEN_TEAMS_EVENT, open);
  }, [navigate]);
}
