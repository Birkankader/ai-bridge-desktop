import { useEffect } from 'react';
import { useNavigate } from 'react-router-dom';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import { OPEN_OFFICE_EVENT } from '@/utils/openOffice';

/**
 * Turns the open-office event into a route change. Mounted once at the app shell, the other half
 * of `openOffice()`. The window keeps its project and workspace in the query, so going back lands
 * on the chat the rail shows.
 */
export function useOfficeNavigation(): void {
  const navigate = useNavigate();
  useEffect(() => {
    const open = () => navigate(withWorkingDir(routeToPath(Route.OFFICE)));
    window.addEventListener(OPEN_OFFICE_EVENT, open);
    return () => window.removeEventListener(OPEN_OFFICE_EVENT, open);
  }, [navigate]);
}
