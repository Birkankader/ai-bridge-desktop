/**
 * Opens the Teams area in this window: the Teams tab or one team's editor, the Agents tab, one
 * agent's editor or a new agent, or the Skills tab, one skill's editor or a new skill.
 *
 * Hook-free like {@link openSettingsAt}: its callers (a palette entry, a button on a card in a
 * chat, the settings panel) either run outside React rendering or sit where no router is
 * mounted, so the request is a window event that {@link useTeamsNavigation} turns into a route
 * change.
 */

/** Window event asking the app shell to open the Teams area in this window. */
export const OPEN_TEAMS_EVENT = 'open-teams';

export interface OpenTeamsDetail {
  /** The tab to open; absent is the Teams tab. */
  tab?: 'teams' | 'agents' | 'skills';
  /** The team whose editor to open; absent opens the list. */
  teamId?: string;
  /** With `tab: 'agents'`: the agent whose editor to open. */
  agent?: string;
  /** With `tab: 'agents'`: open the editor of a new, unsaved agent. */
  newAgent?: boolean;
  /** With `tab: 'skills'`: the skill to open. */
  skill?: string;
  /** With `tab: 'skills'`: open the editor of a new, unsaved skill. */
  newSkill?: boolean;
}

export function openTeams(options?: OpenTeamsDetail): void {
  window.dispatchEvent(new CustomEvent<OpenTeamsDetail>(OPEN_TEAMS_EVENT, { detail: { ...options } }));
}
