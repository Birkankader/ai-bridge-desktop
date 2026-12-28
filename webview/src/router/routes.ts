import {
  Cog6ToothIcon,
  SwatchIcon,
  ShieldCheckIcon,
  CommandLineIcon,
  AdjustmentsHorizontalIcon,
  InformationCircleIcon,
  ArrowsRightLeftIcon,
  BellIcon,
  CodeBracketSquareIcon,
  CpuChipIcon,
  ChatBubbleLeftRightIcon,
  ServerStackIcon,
  SparklesIcon,
  PuzzlePieceIcon,
  KeyIcon,
  ChartBarIcon,
  LinkIcon,
  WrenchScrewdriverIcon,
  LightBulbIcon,
  ComputerDesktopIcon,
  MicrophoneIcon,
} from '@heroicons/react/24/outline';
import type { ComponentType, SVGProps } from 'react';
// Imported from the parameter module rather than WorkingDirContext: that
// context pulls in the api/bridge layer, which would cycle back through here.
import { ROOT_UP_PARAM_KEY, ascentBetween } from '@/contexts/rootUpParam';
import { WORKSPACE_PARAM_KEY, readWorkspaceFromUrl } from '@/contexts/workspaceParam';

/**
 * Icon name enum - every icon reference uses this enum
 * No inline strings
 */
export enum IconName {
  COG = 'Cog6ToothIcon',
  SWATCH = 'SwatchIcon',
  SHIELD_CHECK = 'ShieldCheckIcon',
  COMMAND_LINE = 'CommandLineIcon',
  ADJUSTMENTS = 'AdjustmentsHorizontalIcon',
  INFORMATION_CIRCLE = 'InformationCircleIcon',
  ARROWS_RIGHT_LEFT = 'ArrowsRightLeftIcon',
  BELL = 'BellIcon',
  CODE_BRACKET_SQUARE = 'CodeBracketSquareIcon',
  CPU_CHIP = 'CpuChipIcon',
  CHAT_BUBBLE = 'ChatBubbleLeftRightIcon',
  SERVER_STACK = 'ServerStackIcon',
  SPARKLES = 'SparklesIcon',
  PUZZLE_PIECE = 'PuzzlePieceIcon',
  KEY = 'KeyIcon',
  CHART_BAR = 'ChartBarIcon',
  LINK = 'LinkIcon',
  WRENCH = 'WrenchScrewdriverIcon',
  LIGHT_BULB = 'LightBulbIcon',
  COMPUTER_DESKTOP = 'ComputerDesktopIcon',
  MICROPHONE = 'MicrophoneIcon',
}

/**
 * Application route enum
 * No inline strings - every path is referenced through this enum
 */
export enum Route {
  PROJECT_SELECTOR = '',
  NEW_SESSION = 'sessions/new',
  SESSION = 'sessions/:current_session_id',
  // Reviewing one proposed file edit, addressed by the tool call that asked for
  // it. Its own route rather than a chat sub-view because it is opened as a
  // window of its own, where the only thing carried across is this URL.
  DIFF = 'diff/:tool_use_id',
  // The teams of the built-in agent: a page of the app shell, not a settings page
  // (teams are used, not configured), and one team's editor inside it. Both are
  // global, so they open with no project.
  TEAMS = 'teams',
  TEAM = 'teams/:team_id',
  // The other two tabs of the same area: the agents (the list and one agent's
  // editor, by its name) and the skills (the list and one skill, by its name).
  // Global like the teams.
  AGENTS = 'agents',
  AGENT = 'agents/:agent_name',
  SKILLS = 'skills',
  SKILL = 'skills/:skill_name',
  // The Jira board: the user's issues in columns. Global like the teams, so it
  // opens with no project.
  BOARD = 'board',
  // The scheduled tasks: prompts that run on a timer, each in a chat of its own. Global too.
  SCHEDULED_TASKS = 'scheduled',
  // The guide: what the app can do, by the job to be done. Global too.
  GUIDE = 'guide',
  // The office: everyone on the same office server at their desks, and the token leaderboard. Global too.
  OFFICE = 'office',
  // The mail: what came into the user's Outlook inbox, summed up, and what waits for an answer. Global too.
  MAIL = 'mail',
  SETTINGS = 'settings',
  // Where every "open settings" entry point lands (the shortcut, the user menu,
  // the palette): the first category. Not a category of its own.
  SETTINGS_GENERAL = 'settings/general',
  // One route per settings category, in the order of the settings catalog.
  SETTINGS_MODEL = 'settings/model',
  SETTINGS_PERMISSIONS = 'settings/permissions',
  SETTINGS_CHAT = 'settings/chat',
  SETTINGS_TOOLS = 'settings/tools',
  SETTINGS_COMMANDS = 'settings/commands',
  SETTINGS_PLUGINS = 'settings/plugins',
  SETTINGS_MEMORY = 'settings/memory',
  SETTINGS_USAGE = 'settings/usage',
  SETTINGS_APPEARANCE = 'settings/appearance',
  SETTINGS_SHORTCUTS = 'settings/shortcuts',
  SETTINGS_VOICE = 'settings/voice-control',
  SETTINGS_INTEGRATIONS = 'settings/integrations',
  SETTINGS_SYSTEM = 'settings/system',
  SETTINGS_ABOUT = 'settings/about',
  // Retired category routes. A window restored from desktop-state.json can
  // still name one, so they stay resolvable and redirect (see
  // SETTINGS_REDIRECTS) rather than falling back to the first page.
  SETTINGS_MCP = 'settings/mcp',
  SETTINGS_EDITOR = 'settings/editor',
  SETTINGS_BEHAVIOUR = 'settings/behaviour',
  SETTINGS_NOTIFICATIONS = 'settings/notifications',
  SETTINGS_CLAUDE_CODE = 'settings/claude-code',
  SETTINGS_AGENTS = 'settings/agents',
  SETTINGS_ADVANCED = 'settings/advanced',
  SWITCH_ACCOUNT = 'switch-account',
}

/**
 * Path prefix of the diff review route, shared by its matcher, parser and
 * builder.
 *
 * Declared above `pathToRoute` rather than beside the helpers at the bottom.
 * Module-level order does not matter once the module has finished evaluating,
 * but this one is read on every route lookup, and a value that reads ahead of
 * its declaration is one more thing to reason about when the module is only
 * half-evaluated — which is what a failed hot reload leaves behind.
 */
const DIFF_PATH_PREFIX = '/diff/';

/** Path prefix of one team's editor, shared by its matcher, parser and builder. */
const TEAM_PATH_PREFIX = '/teams/';
/** Path prefix of one agent's editor. */
const AGENT_PATH_PREFIX = '/agents/';
/** Path prefix of one skill. */
const SKILL_PATH_PREFIX = '/skills/';

export interface RouteMeta {
  path: string;
  label: string;
  icon: IconName | null;
  description?: string;
}

/**
 * Combined per-route metadata
 */
export const ROUTE_META: Record<Route, RouteMeta> = {
  [Route.PROJECT_SELECTOR]: {
    path: '/',
    label: 'Select Project',
    icon: null,
  },
  [Route.NEW_SESSION]: {
    path: '/sessions/new',
    label: 'New Session',
    icon: null
  },
  [Route.SESSION]: {
    path: '/sessions/:current_session_id',
    label: 'Session',
    icon: null
  },
  [Route.DIFF]: {
    path: '/diff/:tool_use_id',
    label: 'Review Edit',
    icon: null,
  },
  [Route.TEAMS]: {
    path: '/teams',
    label: 'Teams',
    icon: null,
  },
  [Route.TEAM]: {
    path: '/teams/:team_id',
    label: 'Team',
    icon: null,
  },
  [Route.AGENTS]: {
    path: '/agents',
    label: 'Agents',
    icon: null,
  },
  [Route.AGENT]: {
    path: '/agents/:agent_name',
    label: 'Agent',
    icon: null,
  },
  [Route.SKILLS]: {
    path: '/skills',
    label: 'Skills',
    icon: null,
  },
  [Route.SKILL]: {
    path: '/skills/:skill_name',
    label: 'Skill',
    icon: null,
  },
  [Route.BOARD]: {
    path: '/board',
    label: 'Board',
    icon: null,
  },
  [Route.SCHEDULED_TASKS]: {
    path: '/scheduled',
    label: 'Scheduled tasks',
    icon: null,
  },
  [Route.GUIDE]: {
    path: '/guide',
    label: 'Guide',
    icon: null,
  },
  [Route.OFFICE]: {
    path: '/office',
    label: 'Office',
    icon: null,
  },
  [Route.MAIL]: {
    path: '/mail',
    label: 'Mail',
    icon: null,
  },
  [Route.SWITCH_ACCOUNT]: {
    path: '/switch-account',
    label: 'Switch account',
    icon: IconName.ARROWS_RIGHT_LEFT,
    description: 'Choose authentication method',
  },
  [Route.SETTINGS]: {
    path: '/settings',
    label: 'Settings',
    icon: IconName.COG
  },
  [Route.SETTINGS_GENERAL]: {
    path: '/settings/general',
    label: 'Settings',
    icon: IconName.COG,
  },
  [Route.SETTINGS_MODEL]: {
    path: '/settings/model',
    label: 'Model',
    icon: IconName.CPU_CHIP,
  },
  [Route.SETTINGS_BEHAVIOUR]: {
    path: '/settings/behaviour',
    label: 'Behaviour',
    icon: IconName.SHIELD_CHECK,
  },
  [Route.SETTINGS_CHAT]: {
    path: '/settings/chat',
    label: 'Chat & notifications',
    icon: IconName.CHAT_BUBBLE,
  },
  [Route.SETTINGS_PERMISSIONS]: {
    path: '/settings/permissions',
    label: 'Permissions',
    icon: IconName.SHIELD_CHECK,
  },
  [Route.SETTINGS_COMMANDS]: {
    path: '/settings/commands',
    label: 'Commands & skills',
    icon: IconName.SPARKLES,
  },
  [Route.SETTINGS_PLUGINS]: {
    path: '/settings/plugins',
    label: 'Plugins & hooks',
    icon: IconName.PUZZLE_PIECE,
  },
  [Route.SETTINGS_SHORTCUTS]: {
    path: '/settings/shortcuts',
    label: 'Keyboard shortcuts',
    icon: IconName.KEY,
  },
  [Route.SETTINGS_INTEGRATIONS]: {
    path: '/settings/integrations',
    label: 'Jira, Bitbucket & Office',
    icon: IconName.LINK,
  },
  [Route.SETTINGS_USAGE]: {
    path: '/settings/usage',
    label: 'Usage',
    icon: IconName.CHART_BAR,
  },
  [Route.SETTINGS_EDITOR]: {
    path: '/settings/editor',
    label: 'Editor',
    icon: IconName.CODE_BRACKET_SQUARE,
  },
  [Route.SETTINGS_APPEARANCE]: {
    path: '/settings/appearance',
    label: 'Appearance',
    icon: IconName.SWATCH,
  },
  [Route.SETTINGS_MCP]: {
    path: '/settings/mcp',
    label: 'MCP servers',
    icon: IconName.SERVER_STACK,
  },
  [Route.SETTINGS_AGENTS]: {
    path: '/settings/agents',
    label: 'External agents',
    icon: IconName.COMMAND_LINE,
  },
  [Route.SETTINGS_NOTIFICATIONS]: {
    path: '/settings/notifications',
    label: 'Notifications',
    icon: IconName.BELL,
  },
  [Route.SETTINGS_CLAUDE_CODE]: {
    path: '/settings/claude-code',
    label: 'Claude Code',
    icon: IconName.COMMAND_LINE,
  },
  [Route.SETTINGS_ADVANCED]: {
    path: '/settings/advanced',
    label: 'Advanced',
    icon: IconName.ADJUSTMENTS,
  },
  [Route.SETTINGS_TOOLS]: {
    path: '/settings/tools',
    label: 'Tools & MCP servers',
    icon: IconName.WRENCH,
  },
  [Route.SETTINGS_MEMORY]: {
    path: '/settings/memory',
    label: 'Memory',
    icon: IconName.LIGHT_BULB,
  },
  [Route.SETTINGS_VOICE]: {
    path: '/settings/voice-control',
    label: 'Voice control',
    icon: IconName.MICROPHONE,
  },
  [Route.SETTINGS_SYSTEM]: {
    path: '/settings/system',
    label: 'Computer & remote access',
    icon: IconName.COMPUTER_DESKTOP,
  },
  [Route.SETTINGS_ABOUT]: {
    path: '/settings/about',
    label: 'Updates & about',
    icon: IconName.INFORMATION_CIRCLE,
  },
};

/**
 * Maps the IconName enum to the actual Heroicon components
 */
export const ICON_COMPONENTS: Record<IconName, ComponentType<SVGProps<SVGSVGElement>>> = {
  [IconName.COG]: Cog6ToothIcon,
  [IconName.SWATCH]: SwatchIcon,
  [IconName.SHIELD_CHECK]: ShieldCheckIcon,
  [IconName.COMMAND_LINE]: CommandLineIcon,
  [IconName.ADJUSTMENTS]: AdjustmentsHorizontalIcon,
  [IconName.INFORMATION_CIRCLE]: InformationCircleIcon,
  [IconName.ARROWS_RIGHT_LEFT]: ArrowsRightLeftIcon,
  [IconName.BELL]: BellIcon,
  [IconName.CODE_BRACKET_SQUARE]: CodeBracketSquareIcon,
  [IconName.CPU_CHIP]: CpuChipIcon,
  [IconName.CHAT_BUBBLE]: ChatBubbleLeftRightIcon,
  [IconName.SERVER_STACK]: ServerStackIcon,
  [IconName.SPARKLES]: SparklesIcon,
  [IconName.PUZZLE_PIECE]: PuzzlePieceIcon,
  [IconName.KEY]: KeyIcon,
  [IconName.CHART_BAR]: ChartBarIcon,
  [IconName.LINK]: LinkIcon,
  [IconName.WRENCH]: WrenchScrewdriverIcon,
  [IconName.LIGHT_BULB]: LightBulbIcon,
  [IconName.COMPUTER_DESKTOP]: ComputerDesktopIcon,
  [IconName.MICROPHONE]: MicrophoneIcon,
};

/**
 * Extract the Route enum from a pathname
 */
export function pathToRoute(pathname: string): Route {
  const path = pathname || '/sessions/new';

  // Dynamic session route: /sessions/{id} (excluding /sessions/new)
  if (path.startsWith('/sessions/') && path !== '/sessions/new') {
    return Route.SESSION;
  }

  // Dynamic diff route: /diff/{toolUseId}
  if (path.startsWith(DIFF_PATH_PREFIX)) {
    return Route.DIFF;
  }

  // Dynamic team route: /teams/{id}
  if (path.startsWith(TEAM_PATH_PREFIX) && path.length > TEAM_PATH_PREFIX.length) {
    return Route.TEAM;
  }
  if (path.startsWith(AGENT_PATH_PREFIX) && path.length > AGENT_PATH_PREFIX.length) {
    return Route.AGENT;
  }
  if (path.startsWith(SKILL_PATH_PREFIX) && path.length > SKILL_PATH_PREFIX.length) {
    return Route.SKILL;
  }

  for (const [route, meta] of Object.entries(ROUTE_META)) {
    if (meta.path === path) {
      return route as Route;
    }
  }

  return Route.NEW_SESSION;
}

/**
 * Extract the session ID from a pathname (dynamic routes only)
 * /sessions/new → null, /sessions/{id} → id
 */
export function parseSessionIdFromPath(pathname: string): string | null {
  if (pathname.startsWith('/sessions/') && pathname !== '/sessions/new') {
    return pathname.slice('/sessions/'.length) || null;
  }
  return null;
}

/**
 * Build a path from a session ID
 */
export function sessionToPath(sessionId: string): string {
  return `/sessions/${sessionId}`;
}

/**
 * The tool call a diff review URL is about, or null when the path is not one.
 *
 * Mirrors parseSessionIdFromPath: the id is whatever follows the prefix, left
 * exactly as the backend issued it.
 */
export function parseToolUseIdFromPath(pathname: string): string | null {
  if (!pathname.startsWith(DIFF_PATH_PREFIX)) return null;
  return pathname.slice(DIFF_PATH_PREFIX.length) || null;
}

/** The diff review path for [toolUseId]. */
export function diffToPath(toolUseId: string): string {
  return `${DIFF_PATH_PREFIX}${encodeURIComponent(toolUseId)}`;
}

/** The one path segment after [prefix], decoded, or null when the path is not under it. */
function segmentAfter(pathname: string, prefix: string): string | null {
  if (!pathname.startsWith(prefix)) return null;
  const segment = pathname.slice(prefix.length).split('/')[0];
  if (!segment) return null;
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

/** The team an editor path is about, or null when the path is not one. */
export function parseTeamIdFromPath(pathname: string): string | null {
  return segmentAfter(pathname, TEAM_PATH_PREFIX);
}

/** The editor path of the team [teamId]. */
export function teamToPath(teamId: string): string {
  return `${TEAM_PATH_PREFIX}${encodeURIComponent(teamId)}`;
}

/** The agent an editor path is about, or null when the path is not one. */
export function parseAgentNameFromPath(pathname: string): string | null {
  return segmentAfter(pathname, AGENT_PATH_PREFIX);
}

/** The editor path of the agent [name]. */
export function agentToPath(name: string): string {
  return `${AGENT_PATH_PREFIX}${encodeURIComponent(name)}`;
}

/** The skill a path is about, or null when the path is not one. */
export function parseSkillNameFromPath(pathname: string): string | null {
  return segmentAfter(pathname, SKILL_PATH_PREFIX);
}

/** The path of the skill [name]. */
export function skillToPath(name: string): string {
  return `${SKILL_PATH_PREFIX}${encodeURIComponent(name)}`;
}

/** The tab of the Teams area a route belongs to, or null outside it. */
export type TeamsAreaTab = 'teams' | 'agents' | 'skills';

export function teamsAreaTab(route: Route): TeamsAreaTab | null {
  switch (route) {
    case Route.TEAMS:
    case Route.TEAM:
      return 'teams';
    case Route.AGENTS:
    case Route.AGENT:
      return 'agents';
    case Route.SKILLS:
    case Route.SKILL:
      return 'skills';
    default:
      return null;
  }
}

/**
 * Whether this is the Teams area: its Teams, Agents or Skills tab, or one editor in it. The whole
 * area is global (it opens with no project) and draws its own header, like settings.
 */
export function isTeamsRoute(route: Route): boolean {
  return teamsAreaTab(route) !== null;
}

/**
 * Build a path from the Route enum (static routes only)
 * Use sessionToPath() for the SESSION route
 */
export function routeToPath(route: Route): string {
  return ROUTE_META[route].path;
}

/**
 * Build a path that preserves the current URL's workingDir query parameter
 * The root path (/) is the project selection page, so it does not include workingDir
 */
export function withWorkingDir(path: string, workingDir?: string | null): string {
  if (path === '/') return path;

  const dir = workingDir ?? new URLSearchParams(window.location.search).get('workingDir');
  if (!dir) return path;

  const sep = path.includes('?') ? '&' : '?';
  const base = `${path}${sep}workingDir=${encodeURIComponent(dir)}`;
  // Leaving the directory to the URL means staying where the window is, workspace
  // included. Naming one is going to that project, which is not in the workspace.
  return workingDir === undefined ? withWorkspace(base, readWorkspaceFromUrl()) : base;
}

/**
 * Append `?workspace=` so the window keeps working in a workspace. Omitted
 * without one, which keeps every project URL exactly as it was.
 */
export function withWorkspace(path: string, workspaceId: string | null | undefined): string {
  if (!workspaceId) return path;
  const sep = path.includes('?') ? '&' : '?';
  return `${path}${sep}${WORKSPACE_PARAM_KEY}=${encodeURIComponent(workspaceId)}`;
}

/**
 * Append `?rootUp=` when the anchor sits above the session's own directory.
 *
 * Carries the number of levels rather than the anchor path: the anchor is
 * always an ancestor, so writing it in full would repeat most of `workingDir`
 * again, percent-encoded. Omitted when the two coincide, which keeps every
 * ordinary URL exactly as it was — absent already means "zero levels up".
 */
export function withRootDir(path: string, rootDir: string | null, workingDir: string | null): string {
  if (!rootDir || !workingDir) return path;

  const levels = ascentBetween(workingDir, rootDir);
  if (levels === 0) return path;

  const sep = path.includes('?') ? '&' : '?';
  return `${path}${sep}${ROOT_UP_PARAM_KEY}=${levels}`;
}

/** Query param carrying where to return after a login completes. */
export const FALLBACK_PARAM = 'fallback';

/**
 * Build the login (switch-account) path, remembering `currentPathAndSearch` as a
 * `fallback` query param so a completed login — or a back action — can return the
 * user exactly where they were. Callers navigate to this with a PUSH so the back
 * stack stays intact (#178).
 *
 * Never stacks login-on-login: if the user is already on the switch-account page,
 * the base path is returned unchanged (the existing fallback already points home).
 */
export function loginPathWithFallback(currentPathAndSearch: string): string {
  const base = withWorkingDir(routeToPath(Route.SWITCH_ACCOUNT));
  if (currentPathAndSearch.startsWith(routeToPath(Route.SWITCH_ACCOUNT))) return base;
  const sep = base.includes('?') ? '&' : '?';
  return `${base}${sep}${FALLBACK_PARAM}=${encodeURIComponent(currentPathAndSearch)}`;
}

/**
 * Read the return destination from a login page's `?fallback=` query. Returns null
 * when absent, or when it would loop back to the login page itself (so callers fall
 * back to a safe default like a new session).
 */
export function fallbackFromSearch(search: string): string | null {
  const fb = new URLSearchParams(search).get(FALLBACK_PARAM);
  if (!fb) return null;
  if (fb.startsWith(routeToPath(Route.SWITCH_ACCOUNT))) return null;
  return fb;
}

/**
 * Check whether this is a settings-related route
 */
export function isSettingsRoute(route: Route): boolean {
  return route.startsWith('settings');
}

/**
 * Whether this is the Jira board, the scheduled tasks, the guide, the office or the mail: a page that
 * belongs to no project and draws its own header, like settings.
 */
export function isBoardRoute(route: Route): boolean {
  return route === Route.BOARD || route === Route.SCHEDULED_TASKS || route === Route.GUIDE || route === Route.OFFICE || route === Route.MAIL;
}

/** The paths of the small windows over other programs: they show one page and need no project. */
const SMALL_WINDOW_PATHS: ReadonlySet<string> = new Set(['/dictation', '/voice-control', '/voice-card']);

/** Whether [pathname] is the dictation window's, the voice control bar's or its card's. */
export function isSmallWindowPath(pathname: string): boolean {
  return SMALL_WINDOW_PATHS.has(pathname.replace(/\/+$/, ''));
}

/**
 * Settings pages that no longer exist, and the page that now holds their rows.
 *
 * A window restored from `desktop-state.json` (or an old bookmark or link) can
 * still name one of these, so the app redirects it instead of landing on
 * whatever page happens to be first. The map is one source: the routes in
 * App.tsx are generated from it, and catalog.test.ts checks each target really
 * holds the rows the old page did.
 */
export const SETTINGS_REDIRECTS: Partial<Record<Route, Route>> = {
  [Route.SETTINGS_GENERAL]: Route.SETTINGS_MODEL,
  // Behaviour & permissions was split into Chat, Permissions, Commands & skills,
  // Plugins & hooks and Keyboard shortcuts; its first box was Permissions.
  [Route.SETTINGS_BEHAVIOUR]: Route.SETTINGS_PERMISSIONS,
  [Route.SETTINGS_NOTIFICATIONS]: Route.SETTINGS_CHAT,
  [Route.SETTINGS_CLAUDE_CODE]: Route.SETTINGS_MODEL,
  [Route.SETTINGS_AGENTS]: Route.SETTINGS_MODEL,
  [Route.SETTINGS_ADVANCED]: Route.SETTINGS_ABOUT,
  // Tools and MCP servers are one page. Editor & diff held three rows: opening files went to Computer,
  // the diff of a question to Permissions, Claude's terminal behind its own agent.
  [Route.SETTINGS_MCP]: Route.SETTINGS_TOOLS,
  [Route.SETTINGS_EDITOR]: Route.SETTINGS_SYSTEM,
};

/** The one setting a retired page was about, where the page that holds it now has others before it. */
export const SETTINGS_REDIRECT_SETTING: Partial<Record<Route, string>> = {
  [Route.SETTINGS_MCP]: 'mcp-servers',
  // Behind the agent switch, which a link to one of its settings turns to it.
  [Route.SETTINGS_CLAUDE_CODE]: 'claude-status',
};

/**
 * Check whether this is the Switch account route
 */
export function isSwitchAccountRoute(route: Route): boolean {
  return route === Route.SWITCH_ACCOUNT;
}
