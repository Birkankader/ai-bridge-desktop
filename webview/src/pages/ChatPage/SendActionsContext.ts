import { createContext, useContext } from 'react';

/**
 * The per-send actions the ⋮ menu can offer, and whether each one applies to a
 * given send (issue #356).
 *
 * A context rather than props for the same reason `SectionFoldContext` is one:
 * the menu sits inside `UserMessageRenderer`, below the memoised `MessageBubble`,
 * and threading a prop through would re-render every kind of bubble that
 * component can produce for a value only the user bubble reads.
 *
 * `canRewind` is asked per send rather than computed once in the menu because
 * the answer comes from the whole transcript (the `file-history-snapshot` entry
 * belonging to that send), which the menu does not hold.
 */
export interface SendActionsValue {
  /** Native file-only restores open an explicit preview before writing. */
  nativeRewind?: boolean;
  /**
   * Whether any of these actions can name this send yet. False while a turn is
   * streaming, since the send still carries a locally minted id rather than the
   * uuid the CLI recorded — see `isRecordedSend`.
   */
  canFork: (sendUuid: string) => boolean;
  /** Whether the code can be restored to the state it had at this send. */
  canRewind: (sendUuid: string) => boolean;
  /** Restore the files this send edited, leaving the conversation alone. */
  rewindCode: (sendUuid: string) => void;
  /** Start a new session branched from just before this send. */
  forkConversation: (sendUuid: string) => void;
  /** Both, in that order: the files are restored, then the branch opens. */
  forkAndRewind: (sendUuid: string) => void;
  /**
   * The built-in agent's one step for the same two: the restore's preview and confirmation, and
   * the branch once the restore completed. Absent where the chat cannot restore.
   */
  undoTurn?: (sendUuid: string) => void;
  /**
   * Whether this send is the built-in chat's last turn, ended, so Regenerate and Edit and resend apply:
   * the core takes that turn back and sends the message again. Absent where nothing can send.
   */
  canRegenerate?: (sendUuid: string) => boolean;
  /** Put the files back, take the last turn back and send its message again (edited when `text` is given). */
  regenerate?: (sendUuid: string, text?: string) => void;
  /** What the last send carried, as the journal recorded it: the text the inline editor starts from. */
  editText?: (sendUuid: string) => string | undefined;
  /** The send whose bubble is an inline editor now. */
  editing?: string | null;
  startEdit?: (sendUuid: string) => void;
  cancelEdit?: () => void;
}

export const SendActionsContext = createContext<SendActionsValue | null>(null);

/**
 * `null` when no provider is above. The renderers are used in tests and in
 * surfaces with no transcript behind them, and neither should have to install a
 * provider to draw a bubble — the menu hides the entries instead.
 */
export function useSendActionsValue(): SendActionsValue | null {
  return useContext(SendActionsContext);
}
