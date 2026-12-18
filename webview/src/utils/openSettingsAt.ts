import { Route } from '@/router';
import type { HarnessId } from '@/shared';

/**
 * Opens a settings page at a specific target.
 *
 * Use this for EVERY programmatic jump into settings — a help action, a
 * "configure this" link, a command-palette entry — so they all land on the page
 * the user asked for instead of the landing page.
 *
 * Deliberately hook-free: the most common callers (a toast action, a command
 * palette item, a keyboard shortcut) run OUTSIDE React rendering, where hooks
 * are unavailable. Settings are a page of the app shell, so the request is a
 * window event that {@link useSettingsNavigation} turns into a route change.
 */

/** Window event asking the app shell to open a settings page in this window. */
export const OPEN_SETTINGS_EVENT = 'open-settings';

/** Window event asking the app shell to leave settings for where they were opened from. */
export const CLOSE_SETTINGS_EVENT = 'close-settings';

export interface OpenSettingsDetail {
  /** Which settings page to show. */
  route: Route;
  /** Whose settings to show, on the page that has an agent switch. */
  agent?: HarnessId;
  settingId?: string;
}

/**
 * Open `route` in this window.
 *
 * @param route a settings route (e.g. `Route.SETTINGS_ABOUT`)
 * @param options.agent whose settings to show (e.g. `claude` after a Claude sign-in error)
 */
export async function openSettingsAt(route: Route, options?: Omit<OpenSettingsDetail, 'route'>): Promise<void> {
  window.dispatchEvent(
    new CustomEvent<OpenSettingsDetail>(OPEN_SETTINGS_EVENT, { detail: { route, ...options } }),
  );
}
