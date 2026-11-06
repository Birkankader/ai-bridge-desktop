import { useCallback, useMemo, useState } from 'react';
import toast from 'react-hot-toast';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useApi } from '@/contexts/ApiContext';
import { i18n, useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { getTextContent, type Attachment, type Context, type LoadedMessageDto } from '../../types';
import { canRewindTo, isRecordedSend, recordedUuidOf } from './rewindTargets';
import { canRegenerateTurn, lastNativeTurn } from './regenerate';
import type { SendActionsValue } from './SendActionsContext';
import type { InputMode } from '@/types/chatInput';
import type { SendMessageOptions } from '@/contexts/ChatStreamContext';

/** What sending a built-in chat's last message again needs from the chat stream. */
export interface RegenerateSource {
  isStreaming: boolean;
  inputMode: InputMode;
  /** A delegated child chat: the core refuses to take its turns back, so nothing is offered. */
  isDelegatedChild?: boolean;
  sendMessage?: (
    content: string,
    inputMode: InputMode,
    context?: Context[],
    attachments?: Attachment[],
    options?: SendMessageOptions,
  ) => Promise<boolean>;
}

/**
 * Wires the ⋮ menu's per-send actions to the backend (issue #356).
 *
 * ## Forking creates the branch before it opens it
 *
 * The backend writes the branch's transcript and answers with its id, so by the
 * time the user arrives the shared history is already on disk. Opening it goes
 * through `addNewSession`, the same door every locally created session uses:
 * that is what registers the branch in the list, keeps `rootDir` on the URL, and
 * respects the app's history rule — moving between sessions replaces rather than
 * pushes, so a second `navigate()` here would leave an extra entry behind.
 *
 * The send being forked from rides along as `promptText` and lands in the
 * composer. The branch stops just before it, so without it the user would have
 * to retype from memory the message they were trying to rework.
 *
 * ## Rewinding does not touch the conversation
 *
 * It changes files on disk and says so — that is what separates it from the two
 * fork entries.
 *
 * ## Undoing a built-in agent's turn composes the two
 *
 * Restore first and through its own preview and confirmation, then fork, and only
 * if the restore completed. Neither step edits the chat's journal: the restore is
 * recorded by its own ledger and the fork is a copy ending before the send. So the
 * source chat can always be read again, and a failure between the two leaves the
 * files restored and nothing lost, which the toast says.
 *
 * ## Regenerating the last reply is a send that takes the last turn back
 *
 * The same restore comes first (its dialog in regenerate mode), then an ordinary send carrying
 * `withdrawMessageId`: the core writes one `turn_withdrawn` record and starts a new turn with the
 * original attachments. Only the chat's last turn qualifies; nothing is edited in place.
 */
export function useSendActions(
  messages: LoadedMessageDto[],
  openNativeCheckpoint?: (messageId: string, onUndone?: (restored?: boolean) => void, mode?: 'undo' | 'regenerate') => void,
  regenerateSource?: RegenerateSource,
  /** The chat runtime's `fork` and `rewind` capabilities: what it cannot do is never offered. */
  supported?: { fork: boolean; rewind: boolean },
): SendActionsValue {
  const supportsFork = supported?.fork ?? true;
  const supportsRewind = supported?.rewind ?? true;
  const { t } = useTranslation('chat');
  const bridge = useBridgeContext();
  const { currentSessionId, workingDirectory, addNewSession, sessions } = useSessionContext();
  const api = useApi();

  // The menu identifies a send by the key the transcript is grouped on, which is
  // whatever `uuid` the entry carries — so every answer starts by finding it.
  const sendByKey = useCallback(
    (sendUuid: string) => messages.find((message) => message.uuid === sendUuid),
    [messages],
  );

  const canFork = useCallback(
    (sendUuid: string) => supportsFork && isRecordedSend(sendByKey(sendUuid)),
    [sendByKey, supportsFork],
  );

  const canRewind = useCallback(
    (sendUuid: string) => supportsRewind && (sendByKey(sendUuid)?.runtimeId === 'native'
      ? !!openNativeCheckpoint && messages.some(message => message.nativeEvents?.some(frame => frame.event.type === 'turn_started' && frame.event.messageId === sendUuid))
      : canRewindTo(messages, sendByKey(sendUuid))),
    [messages, sendByKey, openNativeCheckpoint, supportsRewind],
  );

  const [editing, setEditing] = useState<string | null>(null);
  const isStreaming = regenerateSource?.isStreaming ?? true;
  const isDelegatedChild = regenerateSource?.isDelegatedChild ?? false;
  const canRegenerate = useCallback(
    (sendUuid: string) => !!regenerateSource?.sendMessage
      && sendByKey(sendUuid)?.runtimeId === 'native'
      && !isDelegatedChild
      && canRegenerateTurn(messages, sendUuid, isStreaming),
    [regenerateSource?.sendMessage, sendByKey, messages, isStreaming, isDelegatedChild],
  );

  const openFork = useCallback(
    async (sendUuid: string, failedAfterRestore = false) => {
      const failed = (fallback: string) => toast.error(failedAfterRestore ? t('undoTurn.forkFailed') : fallback);
      const send = sendByKey(sendUuid);
      const promptText = send ? getTextContent(send) : '';
      // The uuid the CLI knows this send by; a send still in flight has none, and
      // the menu does not offer the action for one.
      const recorded = recordedUuidOf(send);

      if (!recorded || !currentSessionId || !workingDirectory) {
        failed(t('sendActions.forkFailed'));
        return;
      }

      try {
        // The fork point is worked out by the backend, which holds the whole
        // transcript. Doing it here would only ever see the page on screen, and a
        // send near the top of a long conversation has its predecessor outside it.
        // A native chat answers with its app-owned journal as the source, so it
        // names the send by the recorded message id; a CLI chat names the uuid of
        // the transcript entry.
        const native = send?.runtimeId === 'native';
        const response = await (native
          ? bridge.send<{ status?: string; error?: string; sessionId?: string }>(
              MessageType.FORK_NATIVE_SESSION,
              { sessionId: currentSessionId, messageId: recorded, workingDir: workingDirectory },
            )
          : bridge.send<{ status?: string; error?: string; sessionId?: string }>(
              MessageType.FORK_SESSION,
              { sessionId: currentSessionId, sendUuid: recorded, workingDir: workingDirectory },
            ));
        if (response?.status === 'error' || !response?.sessionId) {
          failed(response?.error || t('sendActions.forkFailed'));
          return;
        }
        /*
         * Registering the branch is also what opens it — `addNewSession`
         * navigates, because for a locally created session the URL change IS the
         * creation.
         *
         * Registering matters on its own too: `SessionLoader` redirects a URL
         * whose session is missing from the list it has loaded, and that list is
         * fetched asynchronously. The branch exists on disk but the webview has
         * not seen it yet, so the route bounced straight back to /sessions/new
         * until this call marked it as one of ours.
         */
        /*
         * The branch is listed under the name of the session it came from.
         *
         * That is what it will be called once the list is re-read anyway: a title
         * comes from the first summary or prompt in the transcript, and the branch
         * copied that part verbatim. Naming it after the forked send instead would
         * put a different name on the row for as long as the local entry lasts,
         * and for a send that reduces to nothing — a task notification, a bare
         * system tag — that name comes out as "No title".
         */
        const originTitle = sessions.find((s) => s.id === currentSessionId)?.title ?? promptText;
        addNewSession(response.sessionId, originTitle, { promptText });
        /*
         * Ask for the transcript explicitly.
         *
         * Registering the branch above is what stops `SessionLoader` from
         * redirecting a URL it cannot find in its list yet, but a locally created
         * session is also one it does not bother loading — it assumes there is
         * nothing on disk. Here there is: the branch was written before this ran.
         */
        api.sessions.load(response.sessionId, workingDirectory).catch((error) => {
          // User-initiated, so no connection check: they just asked for this branch
          // and are looking at a blank conversation without it.
          console.error('[SessionLoader] Failed to load session', response.sessionId, error);
          toast.error(i18n.t('aibridge:errors.loadSession'), { id: 'session-load-failed' });
        });
        toast.success(t('sendActions.forkDone'));
      } catch (error) {
        failed(error instanceof Error ? error.message : t('sendActions.forkFailed'));
      }
    },
    [sendByKey, currentSessionId, workingDirectory, bridge, t, addNewSession, api, sessions],
  );

  const undoTurn = useCallback(
    (sendUuid: string) => {
      openNativeCheckpoint?.(sendUuid, () => {
        void openFork(sendUuid, true);
      });
    },
    [openNativeCheckpoint, openFork],
  );

  const sendMessage = regenerateSource?.sendMessage;
  const inputMode = regenerateSource?.inputMode;
  // Takes the last turn back and sends its message again; `text` is the edit, when there is one.
  const regenerate = useCallback(
    (sendUuid: string, text?: string) => {
      // A built-in send is named by the id the app minted for it, which is also its turn's
      // `messageId` in the journal: the journal's turn is the identity, not the CLI's uuid.
      const turn = lastNativeTurn(messages);
      if (!sendMessage || !inputMode || !turn || turn.messageId !== sendUuid || isDelegatedChild) {
        toast.error(t('regenerate.stale'));
        return;
      }
      const recorded = turn.messageId;
      const go = (restored?: boolean) => {
        setEditing(null);
        const refused = (error: Error) => toast.error(t(restored ? 'regenerate.failedAfterRestore' : 'regenerate.failed', { error: error.message }));
        void sendMessage(text ?? turn.content, inputMode, [], [], { withdrawMessageId: recorded, onRefused: refused })
          .catch(error => refused(error instanceof Error ? error : new Error(String(error))));
      };
      if (openNativeCheckpoint) openNativeCheckpoint(sendUuid, go, 'regenerate');
      else go();
    },
    [messages, sendMessage, inputMode, openNativeCheckpoint, isDelegatedChild, t],
  );
  const editText = useCallback(
    (sendUuid: string) => {
      const turn = lastNativeTurn(messages);
      return turn?.messageId === sendUuid ? turn.content : undefined;
    },
    [messages],
  );
  const startEdit = useCallback((sendUuid: string) => setEditing(sendUuid), []);
  const cancelEdit = useCallback(() => setEditing(null), []);

  const runRewind = useCallback(
    async (sendUuid: string): Promise<boolean> => {
      const recorded = recordedUuidOf(sendByKey(sendUuid));
      if (!recorded || !currentSessionId || !workingDirectory) {
        toast.error(t('sendActions.rewindFailed'));
        return false;
      }
      try {
        const response = await bridge.send<{ status?: string; error?: string; message?: string }>(
          MessageType.REWIND_CODE,
          { sessionId: currentSessionId, sendUuid: recorded, workingDir: workingDirectory },
        );
        if (response?.status === 'error') {
          // The CLI's own sentence, relayed. It explains its refusals better than
          // a translated line of ours could, and it is what a terminal would say.
          toast.error(response.error || t('sendActions.rewindFailed'));
          return false;
        }
        toast.success(t('sendActions.rewindDone'));
        return true;
      } catch (error) {
        toast.error(error instanceof Error ? error.message : t('sendActions.rewindFailed'));
        return false;
      }
    },
    [bridge, sendByKey, currentSessionId, workingDirectory, t],
  );

  const rewindCode = useCallback(
    (sendUuid: string) => {
      if (sendByKey(sendUuid)?.runtimeId === 'native') {
        openNativeCheckpoint?.(sendUuid);
        return;
      }
      void runRewind(sendUuid);
    },
    [runRewind, sendByKey, openNativeCheckpoint],
  );

  const forkAndRewind = useCallback(
    (sendUuid: string) => {
      // A native chat has `undoTurn` instead, which goes through the restore's preview.
      if (sendByKey(sendUuid)?.runtimeId === 'native') return;
      // The files are restored first and the branch opens only if that worked.
      // Navigating first would leave the user in a new session looking at code
      // that was never put back, with the failure toast behind them.
      void runRewind(sendUuid).then((ok) => {
        if (ok) openFork(sendUuid);
      });
    },
    [runRewind, openFork, sendByKey],
  );

  return useMemo(
    () => ({
      canFork,
      canRewind,
      rewindCode,
      forkConversation: (sendUuid: string) => { void openFork(sendUuid); },
      forkAndRewind,
      nativeRewind: !!openNativeCheckpoint,
      undoTurn: openNativeCheckpoint ? undoTurn : undefined,
      canRegenerate,
      regenerate,
      editText,
      editing,
      startEdit,
      cancelEdit,
    }),
    [canFork, canRewind, rewindCode, openFork, forkAndRewind, openNativeCheckpoint, undoTurn, canRegenerate, regenerate, editText, editing, startEdit, cancelEdit],
  );
}
