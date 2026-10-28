/**
 * The state shared by the review page and the review sheet.
 *
 * What is pinned here is how a refusal is worded to Claude, what happens when
 * an answer does not get through (a held approval included: the review stays),
 * and that opening a review asks whether its base has moved. The page's own
 * suite covers the rest of the decisions through the screen.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';
import { AnswerNotDeliveredError } from '@/api/modules/ToolsApi';

const toastError = vi.hoisted(() => vi.fn());
vi.mock('react-hot-toast', () => ({ default: { error: toastError } }));

const getDiffPreview = vi.fn();
const resolveDiff = vi.fn();
const deny = vi.fn();
const refreshDiffPreview = vi.fn();
const api = { tools: { getDiffPreview, resolveDiff, deny, refreshDiffPreview } };
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => api }));
vi.mock('@/i18n', () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

// The pushes of the backend, so a test can send the notice a save raises.
type Push = (message: { payload?: Record<string, unknown> }) => void;
const listeners = new Set<Push>();
vi.mock('@/api/bridge/BridgeClient', () => ({
  getBridgeClient: () => ({
    subscribe: (_type: string, listener: Push) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  }),
}));
function notice(payload: Record<string, unknown>) {
  for (const listener of listeners) listener({ payload });
}

import { useProposalReview } from '../useProposalReview';

const preview = {
  filePath: '/repo/src/cart.js',
  oldContent: 'one\ntwo\nthree\n',
  newContent: 'one\nTWO\nthree\n',
  toolName: 'Edit',
  hunks: [],
  sessionId: 'sess-1',
  controlRequestId: 'ctrl-1',
};

async function loaded(onResolved = vi.fn()) {
  const hook = renderHook(() => useProposalReview('toolu_1', onResolved));
  await waitFor(() => expect(hook.result.current.preview).not.toBeNull());
  return { ...hook, onResolved };
}

beforeEach(() => {
  listeners.clear();
  toastError.mockReset();
  getDiffPreview.mockReset().mockResolvedValue(preview);
  resolveDiff.mockReset().mockResolvedValue({ outcome: 'answered' });
  // Nothing moved, unless a test says so.
  refreshDiffPreview.mockReset().mockResolvedValue({ outcome: 'unchanged', preview });
  deny.mockReset().mockResolvedValue({ status: 'resolved' });
});

describe('useProposalReview', () => {
  it('loads the change and names the file', async () => {
    const { result } = await loaded();

    expect(result.current.fileName).toBe('cart.js');
    expect(result.current.blocks).toHaveLength(1);
    expect(result.current.loading).toBe(false);
  });

  it('has no preview, and is done loading, when the request is already answered', async () => {
    getDiffPreview.mockResolvedValue(null);
    const { result } = renderHook(() => useProposalReview('toolu_1', vi.fn()));

    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.preview).toBeNull();
  });

  describe('opening a review', () => {
    it('asks whether the base moved, once, for this review', async () => {
      await loaded();

      await waitFor(() => expect(refreshDiffPreview).toHaveBeenCalledTimes(1));
      expect(refreshDiffPreview).toHaveBeenCalledWith('toolu_1');
    });

    it('asks nothing for a request that is already answered', async () => {
      getDiffPreview.mockResolvedValue(null);
      const { result } = renderHook(() => useProposalReview('toolu_1', vi.fn()));

      await waitFor(() => expect(result.current.loading).toBe(false));
      expect(refreshDiffPreview).not.toHaveBeenCalled();
    });

    it('draws the file as it is now when it moved while the review was closed', async () => {
      // A reopened review used to show the base it was built on, with no banner,
      // and approving it was held again without a word.
      const moved = { ...preview, oldContent: 'one\ntwo\nthree\nfour\n' };
      refreshDiffPreview.mockResolvedValue({ outcome: 'refreshed', preview: moved });
      const { result } = await loaded();

      await waitFor(() => expect(result.current.preview?.oldContent).toBe(moved.oldContent));
      expect(result.current.baseChanged.change).toBeNull();
    });

    it('raises the banner when the proposal no longer fits the file', async () => {
      refreshDiffPreview.mockResolvedValue({
        outcome: 'unrebuildable',
        reason: 'no-longer-applies',
        preview: null,
      });
      const { result } = await loaded();

      await waitFor(() => expect(result.current.baseChanged.change).not.toBeNull());
      expect(result.current.baseChanged.change).toMatchObject({ reason: 'no-longer-applies' });
      // Still there to read: it is what Claude proposed.
      expect(result.current.preview).not.toBeNull();
    });

    it('raises no banner for a review that was answered in the meantime', async () => {
      refreshDiffPreview.mockResolvedValue({ outcome: 'unknown', preview: null });
      const { result } = await loaded();

      await waitFor(() => expect(refreshDiffPreview).toHaveBeenCalled());
      expect(result.current.baseChanged.change).toBeNull();
    });
  });

  describe('rejectWithReason', () => {
    it('sends the reason with the refusal, as the chat prompt does', async () => {
      const { result, onResolved } = await loaded();

      let ok = false;
      await act(async () => {
        ok = await result.current.rejectWithReason('  Keep the old name.  ');
      });

      expect(ok).toBe(true);
      expect(deny).toHaveBeenCalledWith('toolu_1', 'ctrl-1', 'Keep the old name.', 'sess-1');
      expect(resolveDiff).not.toHaveBeenCalled();
      expect(onResolved).toHaveBeenCalledTimes(1);
    });

    it('is the ordinary refusal when the reason is empty', async () => {
      const { result, onResolved } = await loaded();

      await act(async () => {
        await result.current.rejectWithReason('   ');
      });

      expect(deny).not.toHaveBeenCalled();
      expect(resolveDiff).toHaveBeenCalledWith(expect.objectContaining({ acceptedRanges: [], toolUseId: 'toolu_1' }));
      expect(onResolved).toHaveBeenCalledTimes(1);
    });

    it('stays open, says so, and can be tried again when the refusal does not go through', async () => {
      deny.mockRejectedValueOnce(new Error('nope'));
      const { result, onResolved } = await loaded();

      let ok = true;
      await act(async () => {
        ok = await result.current.rejectWithReason('why');
      });

      expect(ok).toBe(false);
      expect(onResolved).not.toHaveBeenCalled();
      expect(toastError).toHaveBeenCalledWith('diffPage.resolveFailed');
      expect(result.current.resolving).toBe(false);

      await act(async () => {
        ok = await result.current.rejectWithReason('why');
      });
      expect(ok).toBe(true);
    });
  });

  describe('resolve', () => {
    it('reports whether the answer went out', async () => {
      const { result } = await loaded();

      let ok = false;
      await act(async () => {
        ok = await result.current.resolve(true);
      });

      expect(ok).toBe(true);
    });

    it('words an undelivered answer apart from a failed request', async () => {
      resolveDiff.mockRejectedValueOnce(new AnswerNotDeliveredError('gone'));
      const { result, onResolved } = await loaded();

      let ok = true;
      await act(async () => {
        ok = await result.current.resolve(true);
      });

      expect(ok).toBe(false);
      expect(onResolved).not.toHaveBeenCalled();
      expect(toastError).toHaveBeenCalledWith('diffPage.answerNotDelivered');
    });

    it('keeps the review open, raises the banner and reports nothing resolved when the approval is held', async () => {
      // The file moved under the review, so the backend kept the request open and
      // sent nothing. Dismissing the review here left a question open with no
      // surface to answer it on (#359).
      resolveDiff.mockResolvedValueOnce({ outcome: 'held' });
      const { result, onResolved } = await loaded();
      expect(result.current.baseChanged.change).toBeNull();

      let ok = true;
      await act(async () => {
        ok = await result.current.resolve(true);
      });

      expect(ok).toBe(false);
      expect(onResolved).not.toHaveBeenCalled();
      expect(result.current.preview).not.toBeNull();
      expect(result.current.baseChanged.change).toMatchObject({
        blockedApproval: true,
        reason: 'changed',
      });
      expect(result.current.resolving).toBe(false);
      // Nothing was wrong with the request, so there is nothing to apologise for.
      expect(toastError).not.toHaveBeenCalled();
    });

    it('answers for real once the held review is refreshed and approved again', async () => {
      resolveDiff.mockResolvedValueOnce({ outcome: 'held' });
      const { result, onResolved } = await loaded();
      await act(async () => {
        await result.current.resolve(true);
      });
      expect(result.current.baseChanged.change?.blockedApproval).toBe(true);

      const rebuilt = { ...preview, oldContent: 'one\nTWO!\nthree\n' };
      refreshDiffPreview.mockResolvedValueOnce({ outcome: 'refreshed', preview: rebuilt });
      await act(async () => {
        await result.current.baseChanged.refresh();
      });
      expect(result.current.baseChanged.change).toBeNull();
      expect(result.current.preview?.oldContent).toBe(rebuilt.oldContent);

      let ok = false;
      await act(async () => {
        ok = await result.current.resolve(true);
      });
      expect(ok).toBe(true);
      expect(onResolved).toHaveBeenCalledTimes(1);
    });

    it('keeps the reason a notice already gave when the approval is then held', async () => {
      resolveDiff.mockResolvedValueOnce({ outcome: 'held' });
      const { result } = await loaded();
      act(() => {
        notice({ toolUseId: 'toolu_1', reason: 'unreadable', overlapsAccepted: false });
      });

      await act(async () => {
        await result.current.resolve(true);
      });

      expect(result.current.baseChanged.change).toEqual({
        blockedApproval: true,
        reason: 'unreadable',
        overlapsAccepted: false,
      });
    });

    it('answers nothing when there is no request behind the preview', async () => {
      // The same stored change answers the check at open time.
      const anonymous = { ...preview, controlRequestId: undefined };
      getDiffPreview.mockResolvedValue(anonymous);
      refreshDiffPreview.mockResolvedValue({ outcome: 'unchanged', preview: anonymous });
      const { result } = await loaded();

      let ok = true;
      await act(async () => {
        ok = await result.current.resolve(true);
      });

      expect(ok).toBe(false);
      expect(resolveDiff).not.toHaveBeenCalled();
    });
  });
});
