import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useApi } from '@/contexts/ApiContext';
import { useChatStreamMessages } from '@/contexts/ChatStreamContext';
import { getBridgeClient } from '@/api/bridge/BridgeClient';
import { MessageType } from '@/shared';
import { countChanges } from './diffRows';
import { unansweredEditCalls } from './editRecords';

/** A proposal that is really waiting for an answer, with what the file bar needs to list it. */
export interface QueuedProposal {
  toolUseId: string;
  filePath: string;
  added: number;
  removed: number;
}

export interface ProposalQueue {
  /** The proposals waiting, in conversation order, the one asked for among them. */
  proposals: readonly QueuedProposal[];
  /** The toolUseIds to draw (a superset of `proposals` while their previews load). */
  ids: readonly string[];
  currentId: string;
  select(id: string): void;
  /** [id] was answered: drop it and move to a neighbour. */
  markResolved(id: string): void;
}

/**
 * The file edits waiting for the user, starting from the one that was asked for.
 *
 * A turn can leave several edits waiting (parallel tool calls), and the review
 * is one place to go through them: the file stepper of board 2B. The candidates
 * are the edit calls of the conversation that no result has answered yet; each
 * is checked against the backend, which holds a stored change only for a request
 * that is really waiting. Anything without one (auto-approved, still being
 * written) is not a proposal and is left out.
 *
 * The asked-for proposal is always listed. If it turns out to hold nothing to
 * answer it is dropped only when another proposal can take its place; alone, it
 * stays so the sheet can say it is already settled instead of closing on the user.
 */
export function useProposalQueue(initialId: string): ProposalQueue {
  const api = useApi();
  const messages = useChatStreamMessages();
  const candidates = useMemo(() => unansweredEditCalls(messages), [messages]);

  // null: asked, and there is no change waiting under that id.
  const [known, setKnown] = useState<ReadonlyMap<string, (QueuedProposal & { controlRequestId?: string }) | null>>(new Map());
  const [resolved, setResolved] = useState<ReadonlySet<string>>(new Set());
  const [currentId, setCurrentId] = useState(initialId);
  const asked = useRef(new Set<string>());

  const order = useMemo(() => {
    const seen = new Set<string>();
    const list: string[] = [];
    for (const id of candidates.includes(initialId) ? candidates : [initialId, ...candidates]) {
      if (!seen.has(id)) {
        seen.add(id);
        list.push(id);
      }
    }
    return list;
  }, [candidates, initialId]);

  // Written to only while mounted. Not cancelled per run: an id already asked
  // is not asked again, so a cancelled run would leave its answer unread for good.
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  useEffect(() => {
    for (const id of order) {
      if (asked.current.has(id)) continue;
      asked.current.add(id);
      void api.tools
        .getDiffPreview(id)
        .then((preview) => {
          if (!mounted.current) return;
          setKnown((prev) => {
            const next = new Map(prev);
            next.set(
              id,
              preview
                ? {
                    toolUseId: id,
                    filePath: preview.filePath,
                    ...countChanges(preview.oldContent, preview.newContent),
                    controlRequestId: preview.controlRequestId,
                  }
                : null,
            );
            return next;
          });
        })
        .catch((error) => {
          console.error('[ReviewSheet] getDiffPreview failed', error);
          if (mounted.current) setKnown((prev) => new Map(prev).set(id, null));
        });
    }
  }, [api, order]);

  const markResolved = useCallback((id: string) => {
    setResolved((prev) => new Set(prev).add(id));
  }, []);

  // The backend says when a request is answered by any path (the chat prompt, a
  // session rule, the CLI giving up), and an answered proposal has nothing left to review.
  useEffect(() => {
    return getBridgeClient().subscribe(MessageType.PERMISSION_RESOLVED, (message) => {
      const payload = message.payload as { toolUseId?: string; controlRequestId?: string } | undefined;
      for (const [id, entry] of known) {
        if (id === payload?.toolUseId || (entry?.controlRequestId && entry.controlRequestId === payload?.controlRequestId)) {
          markResolved(id);
        }
      }
    });
  }, [known, markResolved]);

  const proposals = useMemo(
    () =>
      order
        .filter((id) => !resolved.has(id))
        .map((id) => known.get(id))
        .filter((entry): entry is QueuedProposal & { controlRequestId?: string } => !!entry),
    [order, resolved, known],
  );

  const ids = useMemo(() => {
    const live = order.filter((id) => !resolved.has(id) && known.get(id) !== null);
    if (live.length > 0) return live;
    // Nothing is waiting any more. The asked-for id stays (unless answered here)
    // so its pane can explain, rather than the sheet vanishing.
    return resolved.has(initialId) ? [] : [initialId];
  }, [order, resolved, known, initialId]);

  // If the proposal on screen goes away, show its neighbour.
  const lastIndex = useRef(0);
  const index = ids.indexOf(currentId);
  if (index >= 0) lastIndex.current = index;
  const effectiveId = index >= 0 ? currentId : (ids[Math.min(lastIndex.current, ids.length - 1)] ?? currentId);

  return { proposals, ids, currentId: effectiveId, select: setCurrentId, markResolved };
}
