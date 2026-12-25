import { useCallback } from 'react';
import { useLocation, useNavigate } from 'react-router-dom';
import { historyIndex, useRouter, type BackgroundLocation } from '@/router';
import { Route } from '@/router/routes';

/**
 * Leave settings, returning to the page they were opened from.
 *
 * `location.state.backgroundLocation` holds that page. We go back in the history to that very entry,
 * over every settings page visited since, so it is as it was left (its own state, its own Back) and
 * no settings page stays between it and the one before. An entry whose place in the history is not
 * known is opened again in place of this one.
 *
 * When opened with nothing behind it (a window of its own, a direct URL) there is no
 * background: fall back to a new session.
 */
export function useCloseSettings(): () => void {
  const { navigate } = useRouter();
  const nav = useNavigate();
  const location = useLocation();

  return useCallback(() => {
    const background: BackgroundLocation | undefined = location.state?.backgroundLocation;
    if (!background) {
      navigate(Route.NEW_SESSION);
      return;
    }
    const here = historyIndex();
    const there = background.historyIndex;
    if (here !== null && typeof there === 'number' && there < here) nav(there - here);
    else nav(`${background.pathname}${background.search}`, { replace: true, state: background.state });
  }, [location.state, nav, navigate]);
}
