import { useNavigate, useLocation, useParams, Location } from 'react-router-dom';
import type { HarnessId } from '@/shared';
import { Route, pathToRoute, routeToPath, isSettingsRoute, withWorkingDir } from './routes';

export interface NavigateOptions {
  backgroundLocation?: Location;
  /** The agent whose settings to show, on the page that has an agent switch. */
  agent?: HarnessId;
  settingId?: string;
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
    nav(path, Object.keys(state).length > 0 ? { state } : undefined);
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
