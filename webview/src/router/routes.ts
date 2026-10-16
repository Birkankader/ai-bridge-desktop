import {
  Cog6ToothIcon,
  SwatchIcon,
  ShieldCheckIcon,
  CommandLineIcon,
  AdjustmentsHorizontalIcon,
  InformationCircleIcon,
  ChartBarSquareIcon,
  ArrowLeftIcon,
  ArrowsRightLeftIcon,
  ArrowUpCircleIcon,
  ComputerDesktopIcon,
  BellIcon,
  LockClosedIcon,
  HeartIcon,
  CodeBracketSquareIcon,
  CpuChipIcon,
} from '@heroicons/react/24/outline';
import type { ComponentType, SVGProps } from 'react';
// Imported from the parameter module rather than WorkingDirContext: that
// context pulls in the api/bridge layer, which would cycle back through here.
import { ROOT_UP_PARAM_KEY, ascentBetween } from '@/contexts/rootUpParam';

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
  CHART_BAR_SQUARE = 'ChartBarSquareIcon',
  INFORMATION_CIRCLE = 'InformationCircleIcon',
  ARROW_LEFT = 'ArrowLeftIcon',
  ARROWS_RIGHT_LEFT = 'ArrowsRightLeftIcon',
  ARROW_UP_CIRCLE = 'ArrowUpCircleIcon',
  COMPUTER_DESKTOP = 'ComputerDesktopIcon',
  BELL = 'BellIcon',
  LOCK_CLOSED = 'LockClosedIcon',
  HEART = 'HeartIcon',
  CODE_BRACKET_SQUARE = 'CodeBracketSquareIcon',
  CPU_CHIP = 'CpuChipIcon',
}

/**
 * Application route enum
 * No inline strings - every path is referenced through this enum
 */
export enum Route {
  PROJECT_SELECTOR = '',
  NEW_SESSION = 'sessions/new',
  SESSION = 'sessions/:current_session_id',
  // Dedicated view for the left session panel. It must use a prefix separate from '/sessions/'
  // so that parseSessionIdFromPath doesn't mistake 'panel' for a session ID.
  SESSION_PANEL = 'session-panel',
  // Reviewing one proposed file edit, addressed by the tool call that asked for
  // it. Its own route rather than a chat sub-view because it is opened as a
  // window of its own — an IDE editor tab, or a browser tab — where the only
  // thing carried across is this URL.
  DIFF = 'diff/:tool_use_id',
  SETTINGS = 'settings',
  SETTINGS_GENERAL = 'settings/general',
  SETTINGS_APPEARANCE = 'settings/appearance',
  SETTINGS_MODEL = 'settings/model',
  SETTINGS_PERMISSIONS = 'settings/permissions',
  SETTINGS_CLI = 'settings/cli',
  SETTINGS_ADVANCED = 'settings/advanced',
  SETTINGS_TUNNEL = 'settings/tunnel',
  SETTINGS_USAGE = 'settings/usage',
  SETTINGS_RELEASES = 'settings/releases',
  SETTINGS_BROWSER = 'settings/browser',
  SETTINGS_IDE = 'settings/ide',
  SETTINGS_ACCOUNT = 'settings/account',
  SETTINGS_ABOUT = 'settings/about',
  SETTINGS_PRIVACY = 'settings/privacy',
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

export interface RouteMeta {
  path: string;
  label: string;
  icon: IconName | null;
  description?: string;
  scopeSupport?: 'both' | 'none';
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
  [Route.SESSION_PANEL]: {
    path: '/session-panel',
    label: 'Sessions',
    icon: null
  },
  [Route.DIFF]: {
    path: '/diff/:tool_use_id',
    label: 'Review Edit',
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
    label: 'General',
    icon: IconName.COG,
    description: 'General settings',
    scopeSupport: 'both',
  },
  [Route.SETTINGS_APPEARANCE]: {
    path: '/settings/appearance',
    label: 'Appearance',
    icon: IconName.SWATCH,
    description: 'Theme and display settings',
    scopeSupport: 'both',
  },
  [Route.SETTINGS_MODEL]: {
    path: '/settings/model',
    label: 'Model',
    icon: IconName.CPU_CHIP,
    description: 'Default model and switching behavior',
    scopeSupport: 'both',
  },
  [Route.SETTINGS_PERMISSIONS]: {
    path: '/settings/permissions',
    label: 'Permissions',
    icon: IconName.SHIELD_CHECK,
    description: 'Tool approval settings',
    scopeSupport: 'both',
  },
  [Route.SETTINGS_CLI]: {
    path: '/settings/cli',
    label: 'CLI',
    icon: IconName.COMMAND_LINE,
    description: 'Claude CLI configuration',
    scopeSupport: 'both',
  },
  [Route.SETTINGS_ADVANCED]: {
    path: '/settings/advanced',
    label: 'Advanced',
    icon: IconName.ADJUSTMENTS,
    description: 'Debug and advanced options',
    scopeSupport: 'both',
  },
  [Route.SETTINGS_TUNNEL]: {
    path: '/settings/tunnel',
    label: 'Tunnel',
    icon: IconName.COMPUTER_DESKTOP,
    description: 'Remote tunnel and sleep prevention',
    scopeSupport: 'none',
  },
  [Route.SETTINGS_USAGE]: {
    path: '/settings/usage',
    label: 'Usage',
    icon: IconName.CHART_BAR_SQUARE,
    description: 'Plan usage limits and quota',
    scopeSupport: 'none',
  },
  [Route.SETTINGS_RELEASES]: {
    path: '/settings/releases',
    label: 'Releases',
    icon: IconName.ARROW_UP_CIRCLE,
    description: 'Release notes and updates',
    scopeSupport: 'none',
  },
  [Route.SETTINGS_BROWSER]: {
    path: '/settings/browser',
    label: 'Browser',
    icon: IconName.BELL,
    description: 'Browser-only options',
    scopeSupport: 'none',
  },
  [Route.SETTINGS_IDE]: {
    path: '/settings/ide',
    label: 'IDE',
    icon: IconName.CODE_BRACKET_SQUARE,
    description: 'IDE integration options',
    scopeSupport: 'none',
  },
  [Route.SETTINGS_ACCOUNT]: {
    path: '/settings/account',
    label: 'Account',
    icon: IconName.SHIELD_CHECK,
    description: 'Profile and authentication',
    scopeSupport: 'none',
  },
  [Route.SETTINGS_ABOUT]: {
    path: '/settings/about',
    label: 'About',
    icon: IconName.INFORMATION_CIRCLE,
    description: 'Version and information',
    scopeSupport: 'none',
  },
  [Route.SETTINGS_PRIVACY]: {
    path: '/settings/privacy',
    label: 'Privacy',
    icon: IconName.LOCK_CLOSED,
    description: 'Telemetry and privacy settings',
    scopeSupport: 'none',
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
  [IconName.CHART_BAR_SQUARE]: ChartBarSquareIcon,
  [IconName.INFORMATION_CIRCLE]: InformationCircleIcon,
  [IconName.ARROW_LEFT]: ArrowLeftIcon,
  [IconName.ARROWS_RIGHT_LEFT]: ArrowsRightLeftIcon,
  [IconName.ARROW_UP_CIRCLE]: ArrowUpCircleIcon,
  [IconName.COMPUTER_DESKTOP]: ComputerDesktopIcon,
  [IconName.BELL]: BellIcon,
  [IconName.LOCK_CLOSED]: LockClosedIcon,
  [IconName.HEART]: HeartIcon,
  [IconName.CODE_BRACKET_SQUARE]: CodeBracketSquareIcon,
  [IconName.CPU_CHIP]: CpuChipIcon,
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
  return `${path}${sep}workingDir=${encodeURIComponent(dir)}`;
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
 * Check whether this is the Switch account route
 */
export function isSwitchAccountRoute(route: Route): boolean {
  return route === Route.SWITCH_ACCOUNT;
}

/**
 * List of settings submenu routes
 */
export const SETTINGS_SUB_ROUTES: Route[] = [
  Route.SETTINGS_GENERAL,
  Route.SETTINGS_APPEARANCE,
  Route.SETTINGS_CLI,
];

/** Legacy deep links keep their destination controls and saved scope values. */
export function settingsGroupForRoute(route: Route): Route {
  if (route === Route.SETTINGS_APPEARANCE) return route;
  if ([Route.SETTINGS_GENERAL, Route.SETTINGS_MODEL, Route.SETTINGS_PERMISSIONS, Route.SETTINGS_IDE, Route.SETTINGS].includes(route)) {
    return Route.SETTINGS_GENERAL;
  }
  return Route.SETTINGS_CLI;
}


/**
 * UI label enum - every UI text label reference uses this enum
 * No inline strings
 */
export enum Label {
  SETTINGS = 'Settings',
  BACK = 'Back',
  CLOSE = 'Close',
  NEW_TAB = 'Open New Tab',
}
