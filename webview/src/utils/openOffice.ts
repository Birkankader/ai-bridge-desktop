/**
 * Opens the office in this window.
 *
 * Hook-free like {@link openBoard}: its callers (a palette entry, the office notice) may sit where
 * no router is mounted, so the request is a window event that {@link useOfficeNavigation} turns into
 * a route change.
 */

/** Window event asking the app shell to open the office in this window. */
export const OPEN_OFFICE_EVENT = 'open-office';

export function openOffice(): void {
  window.dispatchEvent(new CustomEvent(OPEN_OFFICE_EVENT));
}
