/**
 * Opening the review for a pending file-edit request.
 *
 * This hook used to choose the surface itself, from settings the webview had
 * loaded — often without a working directory, so a project's own choice never
 * reached it. The host chooses, from the request, and the hook adds no choice
 * of its own on top of the answer (#359).
 *
 * The review is the sheet over the app's own window: whatever surface the host
 * names, the answer to the caller is that it is already on screen.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook } from '@testing-library/react';

const openReview = vi.fn();
const api = { tools: { openReview } };
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => api }));

import { useOpenDiffReview } from '../useOpenDiffReview';
import { isReviewSheetOpen, resetReviewSheet, useReviewSheetRequest } from '@/components/ReviewSheet/reviewSheetStore';

const open = () => renderHook(() => useOpenDiffReview()).result.current;

beforeEach(() => {
  openReview.mockReset();
  resetReviewSheet();
  openReview.mockResolvedValue({ target: 'built-in-overlay' });
});

describe('useOpenDiffReview', () => {
  it('asks the host to open the review, sending only the id', async () => {
    await open()('toolu_1');

    expect(openReview).toHaveBeenCalledWith('toolu_1');
  });

  it.each(['built-in-window', 'built-in-overlay'])(
    'opens the review sheet when the host names %s',
    async (target) => {
      openReview.mockResolvedValue({ target });

      expect(await open()('toolu_1')).toEqual({ kind: 'opened' });

      expect(isReviewSheetOpen()).toBe(true);
    },
  );

  it('asks the sheet for the proposal behind that request', async () => {
    const { result } = renderHook(() => ({ review: useOpenDiffReview(), shown: useReviewSheetRequest() }));

    await result.current.review('toolu_9');

    await vi.waitFor(() => expect(result.current.shown).toMatchObject({ mode: 'proposal', toolUseId: 'toolu_9' }));
  });

  // A command, a read, an MCP call, or a request answered meanwhile.
  it('reports nothing to show, and leaves the sheet shut, when the host names no surface', async () => {
    openReview.mockResolvedValue({});

    expect(await open()('toolu_1')).toEqual({ kind: 'none' });
    expect(isReviewSheetOpen()).toBe(false);
  });
});
