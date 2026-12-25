// Routes and enums
export {
  Route,
  IconName,
  ROUTE_META,
  ICON_COMPONENTS,
  pathToRoute,
  routeToPath,
  parseSessionIdFromPath,
  sessionToPath,
  parseToolUseIdFromPath,
  diffToPath,
  parseTeamIdFromPath,
  teamToPath,
  parseAgentNameFromPath,
  agentToPath,
  parseSkillNameFromPath,
  skillToPath,
  teamsAreaTab,
  isTeamsRoute,
  isBoardRoute,
  type TeamsAreaTab,
  withWorkingDir,
  withWorkspace,
  isSettingsRoute,
  isSwitchAccountRoute,
  SETTINGS_REDIRECTS,
  SETTINGS_REDIRECT_SETTING,
  type RouteMeta,
} from './routes';

// Hook
export { useRouter, type UseRouterReturn, type BackgroundLocation } from './useRouter';
export { historyIndex } from './historyIndex';
