/**
 * Opens the Jira board in this window.
 *
 * Hook-free like {@link openTeams}: its callers (the user menu, a palette entry) may sit where no
 * router is mounted, so the request is a window event that {@link useBoardNavigation} turns into a
 * route change.
 */

/** Window event asking the app shell to open the Jira board in this window; `detail.tab` names one of its tabs. */
export const OPEN_BOARD_EVENT = 'open-board';

export function openBoard(tab?: 'changelog'): void {
  window.dispatchEvent(new CustomEvent(OPEN_BOARD_EVENT, { detail: { tab } }));
}
