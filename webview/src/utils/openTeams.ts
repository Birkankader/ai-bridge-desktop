/**
 * Opens the Teams page, or one team's editor, in this window.
 *
 * Hook-free like {@link openSettingsAt}: its callers (a palette entry, a button on a card in a
 * chat, the settings panel) either run outside React rendering or sit where no router is
 * mounted, so the request is a window event that {@link useTeamsNavigation} turns into a route
 * change.
 */

/** Window event asking the app shell to open the Teams page in this window. */
export const OPEN_TEAMS_EVENT = 'open-teams';

export interface OpenTeamsDetail {
  /** The team whose editor to open; absent opens the list. */
  teamId?: string;
}

export function openTeams(options?: OpenTeamsDetail): void {
  window.dispatchEvent(new CustomEvent<OpenTeamsDetail>(OPEN_TEAMS_EVENT, { detail: { ...options } }));
}
