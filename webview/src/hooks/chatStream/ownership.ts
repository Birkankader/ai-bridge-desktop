import type { ChatStreamRuntime } from './runtime';

/**
 * Whether a push the core addressed to the session `owner` belongs to the chat this hook shows.
 *
 * A window has one subscription in the core, and it is not always the chat on screen: an empty new
 * chat is still subscribed to the chat open before it, and for a moment after a navigation so is any
 * chat. Every push a session's turn makes (its records, its end, its errors, its echoed messages, its
 * context figures) is therefore checked here before it changes anything, or a reply running in one
 * chat is drawn in another, and its Stop then ends a turn the user was not looking at.
 *
 * - A push with no owner is not about one session (an answer to a request, a broadcast): taken.
 * - A chat that is shown takes its own pushes only.
 * - An empty chat takes the pushes of the chat it is starting, the id reserved for its first send,
 *   and of no other. A caller that reserves no ids (`startingSessionId` not given) keeps the rule
 *   from before: anything but the chat the window just left.
 */
export function ownsPush(rt: ChatStreamRuntime, owner: string | undefined | null): boolean {
  if (!owner) return true;
  const shown = rt.latest.sessionIdRef.current;
  if (shown) return owner === shown;
  const starting = rt.latest.startingSessionIdRef.current;
  if (starting) return owner === starting();
  return owner !== rt.latest.leftSessionIdRef.current;
}
