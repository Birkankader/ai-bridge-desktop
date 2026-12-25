import { useNavigate, useLocation, useParams, Location } from 'react-router-dom';
import type { HarnessId } from '@/shared';
import { Route, pathToRoute, routeToPath, isSettingsRoute, withWorkingDir } from './routes';

/** The page Settings was opened over, with its place in the history (`historyIndex`) when it is known. */
export type BackgroundLocation = Location & { historyIndex?: number | null };

export interface NavigateOptions {
  backgroundLocation?: BackgroundLocation;
  /** The agent whose settings to show, on the page that has an agent switch. */
  agent?: HarnessId;
  settingId?: string;
  /** Takes the place of the current page in the history, so Back does not stop on it. */
  replace?: boolean;
}

export interface UseRouterReturn {
  route: Route;
  params: Record<string, string>;
  navigate: (route: Route, options?: NavigateOptions) => void;
  goBack: () => void;
  isSettings: boolean;
}

/**
 * Router hook - a wrapper around react-router's useNavigate, useLocation and useParams
 */
export function useRouter(): UseRouterReturn {
  const nav = useNavigate();
  const location = useLocation();
  const routeParams = useParams();
  const route = pathToRoute(location.pathname);

  const navigate = (targetRoute: Route, options?: NavigateOptions) => {
    const resolved = targetRoute === Route.SETTINGS ? Route.SETTINGS_MODEL : targetRoute;
    const path = withWorkingDir(routeToPath(resolved));
    const carried = options?.backgroundLocation
      ?? (isSettingsRoute(resolved) ? location.state?.backgroundLocation : undefined);
    const state = { ...(options?.settingId ? { settingId: options.settingId } : {}), ...(carried ? { backgroundLocation: carried } : {}), ...(options?.agent ? { agent: options.agent } : {}) };
    const how = { ...(Object.keys(state).length > 0 ? { state } : {}), ...(options?.replace ? { replace: true } : {}) };
    nav(path, Object.keys(how).length > 0 ? how : undefined);
  };

  const goBack = () => {
    nav(-1);
  };

  return {
    route,
    params: routeParams as Record<string, string>,
    navigate,
    goBack,
    isSettings: isSettingsRoute(route),
  };
}
