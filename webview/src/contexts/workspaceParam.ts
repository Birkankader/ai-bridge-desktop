/**
 * The `workspace` URL parameter: which workspace this window is working in.
 *
 * A workspace window is a project window (`workingDir` is the workspace's main
 * project) plus this id. The rail lists the workspace's chats instead of the
 * project's, and a new chat starts in the workspace. It is a plain id rather than
 * a list of paths: the workspace is stored by the backend, and a URL that spelled
 * out the projects could drift from it.
 *
 * Kept free of imports, like workingDirParam.ts, so the router helpers can use it
 * without pulling in a React context.
 */

export const WORKSPACE_PARAM_KEY = 'workspace';

/** The workspace id in [search] (a query string, with or without the `?`), or null. */
export function readWorkspaceFromSearch(search: string): string | null {
  return new URLSearchParams(search).get(WORKSPACE_PARAM_KEY) || null;
}

/** The workspace id in the page's URL, or null. */
export function readWorkspaceFromUrl(): string | null {
  return readWorkspaceFromSearch(window.location.search);
}

/**
 * The router state key that carries a new chat's reserved session id across a move of its window.
 *
 * A new chat reserves its session id before it sends (a prewarm, or a project linked to it), and the
 * reservation belongs to one place in the history. "Link and save" moves the window into the new
 * workspace by replacing that place, which would otherwise end the reservation: the first send would
 * mint a second id, the prewarmed `claude` would be wasted and the link would be left on an id that
 * is never used. The move names the id it keeps in this state key, and the owner of the reservation
 * follows the new place.
 */
export const KEEP_PENDING_SESSION_KEY = 'keepPendingSession';

/** [state] (a router location's state) with the reserved session id [sessionId] named in it. */
export function withKeptPendingSession(state: unknown, sessionId: string): Record<string, unknown> {
  const base = state && typeof state === 'object' && !Array.isArray(state) ? (state as Record<string, unknown>) : {};
  return { ...base, [KEEP_PENDING_SESSION_KEY]: sessionId };
}

/** The reserved session id a move named in [state], or null. */
export function readKeptPendingSession(state: unknown): string | null {
  if (!state || typeof state !== 'object') return null;
  const kept = (state as Record<string, unknown>)[KEEP_PENDING_SESSION_KEY];
  return typeof kept === 'string' && kept ? kept : null;
}
