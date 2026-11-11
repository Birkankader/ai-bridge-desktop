import { useEffect } from 'react';
import { useNavigate } from 'react-router-dom';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import { OPEN_BOARD_EVENT } from '@/utils/openBoard';

/**
 * Turns the open-board event into a route change. Mounted once at the app shell, the other half
 * of `openBoard()`. The window keeps its project and workspace in the query, so going back lands
 * on the chat the rail shows.
 */
export function useBoardNavigation(): void {
  const navigate = useNavigate();
  useEffect(() => {
    const open = () => navigate(withWorkingDir(routeToPath(Route.BOARD)));
    window.addEventListener(OPEN_BOARD_EVENT, open);
    return () => window.removeEventListener(OPEN_BOARD_EVENT, open);
  }, [navigate]);
}
