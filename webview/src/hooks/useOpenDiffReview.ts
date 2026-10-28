import { useCallback } from 'react';
import { useApi } from '@/contexts/ApiContext';
import { openProposal } from '@/components/ReviewSheet/reviewSheetStore';

/** What a caller learns once the host has been asked to open the review. */
export type OpenDiffResult =
  | { kind: 'opened' }
  /** No change behind the request: not a file edit, or already answered. */
  | { kind: 'none' };

/**
 * Open the review for a pending file-edit request.
 *
 * The host decides whether there is a change to show: it opens a review only when the request
 * holds one (a command, a read or an MCP call has none) and names a surface in its answer, or
 * names none. This hook adds no choice of its own on top of that answer (#359).
 *
 * The review is the sheet over the app's own window (board 2B), whatever surface the host named: the
 * sheet is the app shell's, so it is opened here and there is nothing left for the caller to mount.
 */
export function useOpenDiffReview(): (toolUseId: string) => Promise<OpenDiffResult> {
  const api = useApi();

  return useCallback(
    async (toolUseId: string): Promise<OpenDiffResult> => {
      const { target } = await api.tools.openReview(toolUseId);

      // The host names a surface only when it has a change to show.
      if (!target) return { kind: 'none' };

      openProposal(toolUseId);
      return { kind: 'opened' };
    },
    [api],
  );
}
