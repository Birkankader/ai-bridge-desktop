import { useEffect } from 'react';
import { useNavigate } from 'react-router-dom';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import { OPEN_GUIDE_EVENT } from '@/utils/openGuide';

/**
 * Turns the open-guide event into a route change. Mounted once at the app shell, the other half
 * of `openGuide()`. The window keeps its project and workspace in the query, so going back lands
 * on the chat the rail shows.
 */
export function useGuideNavigation(): void {
  const navigate = useNavigate();
  useEffect(() => {
    const open = () => navigate(withWorkingDir(routeToPath(Route.GUIDE)));
    window.addEventListener(OPEN_GUIDE_EVENT, open);
    return () => window.removeEventListener(OPEN_GUIDE_EVENT, open);
  }, [navigate]);
}
