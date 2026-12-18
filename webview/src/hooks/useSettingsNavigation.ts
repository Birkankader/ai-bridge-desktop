import { useEffect } from 'react';
import { useLocation } from 'react-router-dom';
import { useRouter, isSettingsRoute, pathToRoute } from '@/router';
import { useCloseSettings } from '@/pages/SettingsPage/useCloseSettings';
import {
  CLOSE_SETTINGS_EVENT,
  OPEN_SETTINGS_EVENT,
  type OpenSettingsDetail,
} from '@/utils/openSettingsAt';

/**
 * Turns the settings events into real route changes.
 *
 * `openSettingsAt()` is hook-free by design (its callers — a toast action, a
 * command-palette item, a keyboard shortcut — run outside React), so it can
 * only ASK for navigation by emitting an event. This hook is the other half:
 * mounted once at the app shell, it listens and performs the navigation. The
 * page it was opened from is carried as `backgroundLocation`, so the session
 * underneath stays current and Back to chat returns there.
 */
export function useSettingsNavigation(): void {
  const { navigate } = useRouter();
  const location = useLocation();
  const close = useCloseSettings();

  useEffect(() => {
    const open = (e: Event) => {
      const { route, agent, settingId } = (e as CustomEvent<OpenSettingsDetail>).detail;
      // Opening one settings page from another keeps the chat behind them;
      // opening settings from settings must not name settings as the place to
      // return to.
      const background = location.state?.backgroundLocation
        ?? (isSettingsRoute(pathToRoute(location.pathname)) ? undefined : location);
      navigate(route, { backgroundLocation: background, agent, settingId });
    };
    const onClose = () => close();
    window.addEventListener(OPEN_SETTINGS_EVENT, open);
    window.addEventListener(CLOSE_SETTINGS_EVENT, onClose);
    return () => {
      window.removeEventListener(OPEN_SETTINGS_EVENT, open);
      window.removeEventListener(CLOSE_SETTINGS_EVENT, onClose);
    };
  }, [navigate, location, close]);
}
