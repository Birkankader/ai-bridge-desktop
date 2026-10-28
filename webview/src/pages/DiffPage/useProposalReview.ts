import { useCallback, useEffect, useMemo, useState } from 'react';
import toast from 'react-hot-toast';
import { parseDiffFromFile } from '@pierre/diffs';
import { useApi } from '@/contexts/ApiContext';
import { useTranslation } from '@/i18n';
import { AnswerNotDeliveredError, type DiffPreview } from '@/api/modules/ToolsApi';
import { changeBlocksOf, type ChangeBlock } from './changeBlocks';
import { useHunkDecisions, type HunkDecisions } from './useHunkDecisions';
import { useEditedProposal, type EditedProposal } from './useEditedProposal';
import { useReviewBaseChanged, type UseReviewBaseChangedResult } from './useReviewBaseChanged';

/** Everything a surface needs to review one pending file edit and answer it. */
export interface ProposalReview {
  /** The change under review; null while loading, and once it can no longer be answered. */
  preview: DiffPreview | null;
  loading: boolean;
  /** An answer is on its way, so the controls that send one are off. */
  resolving: boolean;
  /** The last path segment of the file, '' while there is no preview. */
  fileName: string;
  /** The file moved on disk while it was being read (#359). */
  baseChanged: UseReviewBaseChangedResult;
  /** The proposed side as the reviewer has it now, typing included. */
  edited: EditedProposal;
  /** Digest of the original side; changes when the review is rebuilt against another base. */
  baseKey: string;
  /** The runs of changed lines the reviewer decides on, as the renderer draws them. */
  blocks: ChangeBlock[];
  decisions: HunkDecisions;
  /** Whether the change has separable blocks to pick from. */
  canPickHunks: boolean;
  /** Put one block back to untouched: its decision and anything typed in it. */
  resetHunk: (index: number) => void;
  /**
   * Answer the request. `keepEdits` true sends what the reviewer kept (every
   * undecided block counts as kept), false refuses the whole change.
   * Resolves true when the answer reached the CLI. Resolves false when it did
   * not -- and a HELD approval is one of those: the file moved under the review,
   * so the backend kept the request open and sent nothing. The review stays on
   * screen with `baseChanged` raised, and is not reported as resolved.
   */
  resolve: (keepEdits: boolean, allowAllEditsThisSession?: boolean) => Promise<boolean>;
  /**
   * Refuse the change and tell Claude why, as the chat prompt's text box does.
   * An empty reason is a plain refusal. Resolves true when the answer reached the CLI.
   */
  rejectWithReason: (reason: string) => Promise<boolean>;
}

/**
 * The state behind reviewing one proposed file edit: the fetched change, the
 * reviewer's per-block decisions and typing, and the way to answer.
 *
 * Shared by the review page (`/diff/:id`, the IDE tab, the browser overlay) and
 * the review sheet, so both decide the same way: a second copy of this logic is
 * a second place for "kept nothing" and "edited back to the original" to mean
 * something different.
 *
 * [onResolved] is told once an answer has gone out; what that dismisses (a
 * window, an overlay, a sheet) is the surface's to say.
 */
export function useProposalReview(toolUseId: string, onResolved: () => void): ProposalReview {
  const api = useApi();
  const { t } = useTranslation('chat');

  const [preview, setPreview] = useState<DiffPreview | null>(null);
  const [loading, setLoading] = useState(true);
  const [resolving, setResolving] = useState(false);
  // The review a preview was fetched for: the one the check at open time is about.
  const [fetchedFor, setFetchedFor] = useState<string | null>(null);

  useEffect(() => {
    if (!toolUseId) {
      setLoading(false);
      return;
    }
    let cancelled = false;
    setLoading(true);
    void api.tools
      .getDiffPreview(toolUseId)
      .then((result) => {
        if (cancelled) return;
        setPreview(result);
        setFetchedFor(result ? toolUseId : null);
      })
      .catch((error) => {
        // A fetch that fails leaves nothing to review, which is what the
        // unavailable view already says; without this the rejection went
        // unhandled and the page kept whatever preview it had before.
        console.error('[DiffPage] getDiffPreview failed', error);
        if (!cancelled) setPreview(null);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [api, toolUseId]);

  /*
   * The file under this review can move while it is being read (#359).
   *
   * Redrawing from the refreshed preview resets the reviewer's picks, and that
   * is deliberate: their decisions address line numbers on a base that just
   * changed, so carrying them over would point at moved lines — the same class
   * of mistake as the bug this guards against.
   */
  const baseChanged = useReviewBaseChanged(toolUseId, setPreview);
  const { refresh: refreshBase, markHeld } = baseChanged;

  /*
   * Ask whether the base moved as soon as there is a review to look at.
   *
   * The notice that the file moved is a push, and a push is only heard by a
   * window that is open when it is sent. A review closed and opened again --
   * the sheet dismissed after a warning, or after a held approval -- would
   * otherwise draw the stale base with no banner, and approving it would be
   * held again with nothing on screen to say why. The same request the Refresh
   * button sends answers it: the preview is rebuilt against the file as it is
   * now, and when it cannot be rebuilt the banner says so.
   */
  useEffect(() => {
    if (!toolUseId || fetchedFor !== toolUseId) return;
    void refreshBase();
  }, [fetchedFor, toolUseId, refreshBase]);

  /**
   * A short digest of the base, identifying WHICH content the review stands on.
   *
   * Used to remount the renderer when the review is rebuilt (see the key on
   * ReviewDiffSurface). Not a hash for any security purpose — it only has to
   * change when the text does, cheaply, on files that can run to thousands of
   * lines.
   */
  const baseKey = useMemo(() => {
    const text = preview?.oldContent ?? '';
    let h = 0;
    for (let i = 0; i < text.length; i++) {
      h = (Math.imul(31, h) + text.charCodeAt(i)) | 0;
    }
    return `${text.length}:${h}`;
  }, [preview?.oldContent]);

  const hunks = useMemo(() => preview?.hunks ?? [], [preview]);
  // The proposed side as the reviewer has it now, and which parts they typed
  // into. The diff is rendered from this, so an edit survives resolving a block
  // elsewhere in the file — rebuilding from the untouched proposal is what used
  // to drop every edit but the last.
  const edited = useEditedProposal(preview?.newContent ?? '', hunks);

  /*
   * The blocks the reviewer decides on, taken from what the RENDERER draws
   * rather than from the backend's hunks.
   *
   * The two disagree: `computeHunks` merges edits that sit within three lines
   * of each other, the renderer keeps them apart. Deciding by the backend's
   * units left visible changes with no controls at all — four blocks on screen,
   * two pairs of buttons.
   */
  const blocks = useMemo(() => {
    if (!preview) return [];
    const name = preview.filePath.split(/[\\/]/).pop() ?? preview.filePath;
    return changeBlocksOf(
      parseDiffFromFile(
        { name, contents: preview.oldContent },
        { name, contents: preview.newContent },
      ),
    );
  }, [preview]);

  const decisions = useHunkDecisions(blocks);

  /*
   * Reset puts one hunk back to untouched — both halves of that.
   *
   * The edit tracking is only half: dropping the "this hunk was typed into"
   * mark leaves an ANSWERED hunk answered, so on a hunk that was accepted and
   * never typed into (the ordinary case) Reset did nothing at all — the button
   * was there, the reviewer pressed it, and the hunk stayed decided.
   *
   * Reopening the question is the other half, and it is what separates Reset
   * from Back: Back keeps what was typed and only reopens, Reset discards the
   * edit as well. Both have to reopen, or neither undoes anything visible.
   */
  const resetHunk = useCallback(
    (index: number) => {
      edited.resetHunk(index);
      decisions.reset(index);
    },
    [edited, decisions],
  );

  /*
   * Whether the reviewer can pick parts of this change.
   *
   * They cannot when the change has no separable blocks — a whole-file rewrite
   * with nothing unchanged between edits. There is nothing to pick apart there,
   * and offering controls that decide nothing would be worse than none.
   */
  const canPickHunks = blocks.length > 0;

  /*
   * The regions to write.
   *
   * With no split to work from, the whole proposal is the only region we can
   * name — which is what this screen sent for every review before it could pick.
   */
  const acceptedRanges = useMemo(() => {
    if (!preview) return [];
    if (canPickHunks) return decisions.acceptedRanges;
    return [
      {
        oldStart: 0,
        oldEnd: lineCount(preview.oldContent),
        newStart: 0,
        newEnd: lineCount(preview.newContent),
      },
    ];
  }, [preview, canPickHunks, decisions.acceptedRanges]);

  const resolve = useCallback(
    async (keepEdits: boolean, allowAllEditsThisSession = false): Promise<boolean> => {
      if (!preview?.sessionId || !preview.controlRequestId) return false;
      setResolving(true);
      try {
        const result = await api.tools.resolveDiff({
          toolUseId,
          controlRequestId: preview.controlRequestId,
          sessionId: preview.sessionId,
          // What the reviewer kept. Empty is a refusal, which is exactly what
          // Reject means and also what unticking every hunk means.
          acceptedRanges: keepEdits ? acceptedRanges : [],
          // Reject discards any edit: refusing a change is not a way to write
          // a different one.
          editedContent: keepEdits && edited.isEdited ? edited.contents : undefined,
          // "Allow all edits": answers this request as Confirm does, and stops
          // the following ones being asked at all (#393). Offered here for the
          // same reason it is offered in the IDE's review — a reviewer looking
          // at a diff should not have to find the chat prompt to escape.
          allowAllEditsThisSession,
        });
        if (result.outcome === 'held') {
          // The file moved under the review and the backend kept the request
          // open: nothing was sent. Dismissing the review here would leave the
          // question open with nothing on screen saying why. It stays, with the
          // banner that offers the rebuild (#359).
          markHeld();
          return false;
        }
        // Answered, so the window has done its job. In an IDE the backend closes
        // the tab; elsewhere this is what dismisses it.
        onResolved();
        return true;
      } catch (error) {
        // Not answered, so the window stays: closing it is what tells the
        // reviewer the decision was taken, and the request is still open. The
        // buttons come back below. The two failures are worded apart because
        // the next step differs -- an undelivered answer means the session
        // itself is gone, a rejected request is worth simply pressing again.
        console.error('[DiffPage] resolveDiff failed', error);
        toast.error(
          error instanceof AnswerNotDeliveredError
            ? t('diffPage.answerNotDelivered')
            : t('diffPage.resolveFailed'),
        );
        return false;
      } finally {
        setResolving(false);
      }
    },
    [
      api,
      preview,
      toolUseId,
      onResolved,
      t,
      markHeld,
      acceptedRanges,
      edited.isEdited,
      edited.contents,
    ],
  );

  const rejectWithReason = useCallback(
    async (reason: string): Promise<boolean> => {
      const text = reason.trim();
      // Nothing to say is the ordinary refusal, which RESOLVE_DIFF already makes.
      if (!text) return resolve(false);
      if (!preview?.sessionId || !preview.controlRequestId) return false;
      setResolving(true);
      try {
        // The chat prompt's "No, and tell Claude what to do differently" box
        // sends exactly this, so the reason reaches Claude the way it always
        // has: as the text of the declined tool result.
        await api.tools.deny(toolUseId, preview.controlRequestId, text, preview.sessionId);
        onResolved();
        return true;
      } catch (error) {
        console.error('[DiffPage] deny with a reason failed', error);
        toast.error(t('diffPage.resolveFailed'));
        return false;
      } finally {
        setResolving(false);
      }
    },
    [api, preview, toolUseId, onResolved, t, resolve],
  );

  const fileName = useMemo(
    () => (preview ? (preview.filePath.split(/[\\/]/).pop() ?? preview.filePath) : ''),
    [preview],
  );

  return {
    preview,
    loading,
    resolving,
    fileName,
    baseChanged,
    edited,
    baseKey,
    blocks,
    decisions,
    canPickHunks,
    resetHunk,
    resolve,
    rejectWithReason,
  };
}

/** Lines in [text], counting the way the backend's ranges do. */
function lineCount(text: string): number {
  if (text === '') return 0;
  const withoutTrailing = text.endsWith('\n') ? text.slice(0, -1) : text;
  return withoutTrailing.split('\n').length;
}
