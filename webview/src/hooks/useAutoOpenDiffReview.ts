import { useEffect, useRef } from 'react';
import { useAutoOpenDiffEnabled } from './useIdeDiffAvailable';
import { useOpenDiffReview, type OpenDiffResult } from './useOpenDiffReview';

/*
 * The requests already opened.
 *
 * Module scope rather than a ref, because the thing it has to survive is a
 * REMOUNT. StrictMode mounts every component twice in development, and a ref
 * starts empty on the second mount — so a per-mount guard lets exactly the case
 * it was written for through, and the developer sees the review open twice.
 *
 * Never pruned. A session's worth of tool-call ids is a handful of strings, and
 * forgetting one is what would reopen a review the user had closed.
 */
const openedRequests = new Set<string>();

/** Test seam: forget what has been opened, so cases do not leak into each other. */
export function resetOpenedDiffReviews(): void {
  openedRequests.clear();
}

/**
 * Open the review as soon as a file-edit request arrives, without being asked.
 *
 * This is what the IDE already does: the backend opens a diff tab the moment the
 * permission prompt goes up (see openDiffTabForPermission), so an IDE user is
 * looking at the change while they answer. In a browser that same backend call
 * lands on a no-op bridge — the comment there says "the webview opens its own
 * tab or overlay", and this is that half, which had been missing. Until it
 * existed a browser user had to click the file name to see what they were
 * approving.
 *
 * Whether to open is not decided here. The hook asks the backend to open the
 * review, and the backend opens one only if the request holds a change (a
 * command, a read or an MCP call has none), answering with no surface otherwise.
 * Reading a tool name list here instead would be a second copy of that rule,
 * free to drift. The request carries only the id: the backend reads the change
 * itself, so nothing is downloaded just to see whether there is one.
 */
export function useAutoOpenDiffReview(
  toolUseId: string | undefined,
  onOverlay: ((toolUseId: string) => void) | undefined,
): void {
  const openDiffReview = useOpenDiffReview();
  const autoOpen = useAutoOpenDiffEnabled();

  // Held in a ref so the effect below depends on the request alone. Both of
  // these change identity on renders that have nothing to do with a new
  // request, and depending on them would re-run the open.
  const latest = useRef<{
    open: (id: string) => Promise<OpenDiffResult>;
    onOverlay?: (id: string) => void;
  }>({ open: openDiffReview, onOverlay });
  latest.current = { open: openDiffReview, onOverlay };

  useEffect(() => {
    if (!toolUseId) return;
    // Asked not to. The prompt still goes up; only this unprompted open stands
    // down, leaving the file name in it as the way to reach the review (#349).
    if (!autoOpen) return;
    if (openedRequests.has(toolUseId)) return;

    let cancelled = false;
    void (async () => {
      // A tick first, so a run that is cleaned up at once (StrictMode's second
      // mount) stands down before it claims anything or sends a request.
      await Promise.resolve();
      if (cancelled || openedRequests.has(toolUseId)) return;
      openedRequests.add(toolUseId);

      const result = await latest.current.open(toolUseId);
      // No change to show means this is not a file edit — a command, a read, an
      // MCP call. Those get the prompt and nothing else. The claim is released
      // so a prompt with no diff does not block a later real one under the id.
      if (result.kind === 'none') {
        openedRequests.delete(toolUseId);
        return;
      }
      // The overlay is mounted by whoever owns the screen it covers, so it comes
      // back as something for the caller to do rather than something done.
      if (!cancelled && result.kind === 'overlay') {
        latest.current.onOverlay?.(result.toolUseId);
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [toolUseId, autoOpen]);
}
