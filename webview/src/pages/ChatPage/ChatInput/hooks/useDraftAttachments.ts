import { useEffect, useRef, useState } from 'react';
import type { Attachment } from '@/types/attachment';
import { draftKeyOf } from '@/utils/chatDraft';
import { loadDraftAttachments, saveDraftAttachments } from '../draftAttachments';

interface Params {
  sessionId: string | null;
  workingDirectory: string | null;
  isNewlyCreatedSession?: (sessionId: string) => boolean;
  attachments: Attachment[];
  restoreAttachments: (attachments: Attachment[]) => void;
  clearAttachments: () => void;
}

/**
 * The chips above the composer belong to the draft: they are saved as they change and
 * come back with its text, in a chat and in a new chat that has no id yet.
 *
 * The first send of a new chat turns it into a chat: nothing is cleared then, because
 * the send itself takes away what it accepted, and the new chat's saved copy goes.
 */
export function useDraftAttachments({
  sessionId,
  workingDirectory,
  isNewlyCreatedSession,
  attachments,
  restoreAttachments,
  clearAttachments,
}: Params): { loadedKey: string | null } {
  const draftKey = draftKeyOf(sessionId, workingDirectory);
  const previous = useRef<{ key: string; sessionId: string | null } | null>(null);
  // The draft whose chips are on screen. Null while they load: saving then would write
  // an empty list, or the last chat's, over this draft's.
  const shown = useRef<string | null>(null);
  // The same, as state: the draft whose saved chips are on screen, or null while they load. A caller
  // that adds a chip of its own waits for its draft's key here, so the load cannot replace it.
  const [loadedKey, setLoadedKey] = useState<string | null>(null);

  useEffect(() => {
    const was = previous.current;
    if (was?.key === draftKey) return;
    previous.current = { key: draftKey, sessionId };
    if (was && was.sessionId === null && sessionId && isNewlyCreatedSession?.(sessionId)) {
      saveDraftAttachments(was.key, []);
      shown.current = draftKey;
      setLoadedKey(draftKey);
      return;
    }
    shown.current = null;
    setLoadedKey(null);
    if (was) clearAttachments();
    let live = true;
    void loadDraftAttachments(draftKey).then((loaded) => {
      if (!live) return;
      shown.current = draftKey;
      restoreAttachments(loaded);
      setLoadedKey(draftKey);
    });
    return () => {
      live = false;
      // Unmounted or moved on before it loaded: the next run starts over.
      if (shown.current === null) previous.current = was;
    };
    // The callbacks are stable, and what they do does not depend on when they were made.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [draftKey, sessionId]);

  useEffect(() => {
    if (shown.current === draftKey) saveDraftAttachments(draftKey, attachments);
  }, [attachments, draftKey]);

  return { loadedKey };
}
