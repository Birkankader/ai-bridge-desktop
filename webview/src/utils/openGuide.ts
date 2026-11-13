/**
 * Opens the guide in this window.
 *
 * Hook-free like {@link openBoard}: its callers (the user menu, a palette entry, the welcome
 * screen) may sit where no router is mounted, so the request is a window event that
 * {@link useGuideNavigation} turns into a route change.
 */

/** Window event asking the app shell to open the guide in this window. */
export const OPEN_GUIDE_EVENT = 'open-guide';

export function openGuide(): void {
  window.dispatchEvent(new CustomEvent(OPEN_GUIDE_EVENT));
}
