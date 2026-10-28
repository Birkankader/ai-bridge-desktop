import { isEscapeLayerOpen } from '@/components/escapeLayer';

/**
 * Surfaces that take Escape for themselves, so the composer's own Escape (stop
 * the reply, or the three-tap offer to stop background tasks) stands aside.
 *
 * - any open layer: a dialog, the drawer, a picker, a menu (see escapeLayer);
 * - a question waiting in the stream (approval, plan, AskUserQuestion). It
 *   denies the request and ends the turn in one step; interrupting first would
 *   stop the turn and leave that request unanswered. The composer used to be
 *   gone while a question was open, so this never came up before the card moved
 *   into the stream.
 */
const WAITING_QUESTION = '[data-prompt-dock]';

export function escapeIsOwnedElsewhere(root: ParentNode = document): boolean {
  return isEscapeLayerOpen(root) || root.querySelector(WAITING_QUESTION) !== null;
}
