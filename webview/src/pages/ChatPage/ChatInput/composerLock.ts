import { SessionState } from '@/types';
import { isSessionConflict } from '../StreamErrorBanner/SessionConflictErrorBanner';

/**
 * Whether the composer refuses input.
 *
 * Only a session another backend owns locks it — sending there would branch
 * the transcript, and its banner offers to reclaim the session. Every other
 * error leaves the conversation usable: an error that arrived between turns
 * (a crashed idle CLI, retries that ran out while the network was down) used
 * to leave the session in the error state with no turn left to end it, so the
 * composer stayed locked until the user switched chats.
 */
export function isComposerLocked(sessionState: SessionState, error: Error | null, workingDirectory: string | null): boolean {
  if (!workingDirectory) return true;
  return sessionState === SessionState.Error && error !== null && isSessionConflict(error);
}
