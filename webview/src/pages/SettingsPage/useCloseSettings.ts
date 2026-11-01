import { useCallback } from 'react';
import { useLocation, useNavigate } from 'react-router-dom';
import { useRouter } from '@/router';
import { Route } from '@/router/routes';

/**
 * Leave settings, returning to the session they were opened from.
 *
 * When opened from a chat (user menu, Ctrl+,), `location.state.backgroundLocation`
 * holds that session. We navigate straight there with `replace` so the
 * WHOLE settings stack collapses at once — history-back would only step one
 * sidebar sub-route at a time and not actually leave the page.
 *
 * When opened with no chat behind it (a window of its own, a direct URL) there is no
 * background: fall back to a new session.
 */
export function useCloseSettings(): () => void {
  const { navigate } = useRouter();
  const nav = useNavigate();
  const location = useLocation();

  return useCallback(() => {
    const bg = location.state?.backgroundLocation;
    if (bg) {
      nav(`${bg.pathname}${bg.search}`, { replace: true });
    } else if (location.key === 'default') {
      navigate(Route.NEW_SESSION);
    } else {
      navigate(Route.NEW_SESSION);
    }
  }, [location.state, location.key, nav, navigate]);
}
