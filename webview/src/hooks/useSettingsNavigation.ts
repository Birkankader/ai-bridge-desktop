import { useEffect } from 'react';
import { useLocation } from 'react-router-dom';
import { useRouter, historyIndex, isSettingsRoute, pathToRoute } from '@/router';
import { letGoOfField } from '@/pages/SettingsPage/common/letGoOfField';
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
      letGoOfField();
      const { route, agent, settingId } = (e as CustomEvent<OpenSettingsDetail>).detail;
      // Opening one settings page from another keeps the chat behind them;
      // opening settings from settings must not name settings as the place to
      // return to.
      const here = pathToRoute(location.pathname);
      const background = location.state?.backgroundLocation
        ?? (isSettingsRoute(here) ? undefined : { ...location, historyIndex: historyIndex() });
      // The page already open takes its own place, so Back never stops on a second copy of it.
      navigate(route, { backgroundLocation: background, agent, settingId, replace: here === route });
    };
    const onClose = () => {
      letGoOfField();
      close();
    };
    // The web view's own Back (Alt+Left, a mouse button) takes the page off too; caught before the
    // router hears of it, while the field is still there to save.
    const onBack = () => { if (isSettingsRoute(pathToRoute(location.pathname))) letGoOfField(); };
    window.addEventListener('popstate', onBack, true);
    window.addEventListener(OPEN_SETTINGS_EVENT, open);
    window.addEventListener(CLOSE_SETTINGS_EVENT, onClose);
    return () => {
      window.removeEventListener('popstate', onBack, true);
      window.removeEventListener(OPEN_SETTINGS_EVENT, open);
      window.removeEventListener(CLOSE_SETTINGS_EVENT, onClose);
    };
  }, [navigate, location, close]);
}
