/**
 * Showing the review without being asked.
 *
 * The rules that matter here are about NOT opening: not twice for one request,
 * and not for a prompt with no change in it.
 */
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { renderHook, waitFor } from '@testing-library/react';

const openDiffReview = vi.fn();
vi.mock('../useOpenDiffReview', () => ({ useOpenDiffReview: () => openDiffReview }));

// Whether the user wants the review to arrive uninvited at all.
const autoOpenEnabled = vi.fn();
vi.mock('../useAutoOpenDiffEnabled', () => ({
  useAutoOpenDiffEnabled: () => autoOpenEnabled(),
}));

import { useAutoOpenDiffReview, resetOpenedDiffReviews } from '../useAutoOpenDiffReview';

/**
 * Let the hook's open finish.
 *
 * It waits a tick before asking, so a single microtask tick returns while the
 * open is still pending — asserting "did not open" at that point passes against
 * a hook that is about to. A macrotask clears the whole chain.
 */
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeEach(() => {
  openDiffReview.mockReset().mockResolvedValue({ kind: 'opened' });
  autoOpenEnabled.mockReturnValue(true);
  // The guard outlives a mount by design, so it has to be cleared between cases
  // or the first test's id suppresses every later one.
  resetOpenedDiffReviews();
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('useAutoOpenDiffReview', () => {
  it('opens the review for a file edit', async () => {
    renderHook(() => useAutoOpenDiffReview('toolu_1'));

    await waitFor(() => expect(openDiffReview).toHaveBeenCalledWith('toolu_1'));
  });

  // A command, a read, an MCP call. The prompt is the whole interaction: one
  // request, answered with no surface.
  it('claims nothing when the request has no change to show', async () => {
    openDiffReview.mockResolvedValue({ kind: 'none' });

    const { unmount } = renderHook(() => useAutoOpenDiffReview('toolu_1'));
    await waitFor(() => expect(openDiffReview).toHaveBeenCalledTimes(1));
    await settle();
    unmount();

    // Not claimed: a later prompt under the same id that does hold a change opens.
    openDiffReview.mockResolvedValue({ kind: 'opened' });
    renderHook(() => useAutoOpenDiffReview('toolu_1'));
    await waitFor(() => expect(openDiffReview).toHaveBeenCalledTimes(2));
  });

  /*
   * Turned off, nothing arrives uninvited (#349).
   *
   * It must not even ask: that request is what claims the id, and claiming it
   * would block the click that is now the only way in.
   */
  it('opens nothing when the user turned the automatic open off', async () => {
    autoOpenEnabled.mockReturnValue(false);

    renderHook(() => useAutoOpenDiffReview('toolu_1'));

    await settle();
    expect(openDiffReview).not.toHaveBeenCalled();
  });

  it('opens once however often it re-renders', async () => {
    const { rerender } = renderHook(() => useAutoOpenDiffReview('toolu_1'));
    await waitFor(() => expect(openDiffReview).toHaveBeenCalledTimes(1));

    rerender();
    rerender();

    await settle();
    expect(openDiffReview).toHaveBeenCalledTimes(1);
  });

  /*
   * StrictMode mounts, unmounts and mounts again in development, so the effect
   * runs twice for one request. This is the case a per-mount guard cannot catch
   * — it starts empty on the second mount — and the reason the set of opened
   * requests lives at module scope.
   */
  it('asks once when StrictMode runs the effect twice', async () => {
    renderHook(() => useAutoOpenDiffReview('toolu_1'), { reactStrictMode: true });

    await waitFor(() => expect(openDiffReview).toHaveBeenCalledExactlyOnceWith('toolu_1'));
    await settle();
    expect(openDiffReview).toHaveBeenCalledTimes(1);
  });

  it('opens once when the effect runs twice for the same request', async () => {
    const { unmount } = renderHook(() => useAutoOpenDiffReview('toolu_1'));
    await waitFor(() => expect(openDiffReview).toHaveBeenCalledTimes(1));
    unmount();

    // Same id again. Only a guard keyed by request can tell this from a genuine
    // second prompt.
    renderHook(() => useAutoOpenDiffReview('toolu_1'));

    await settle();
    expect(openDiffReview).toHaveBeenCalledTimes(1);
  });

  it('opens again for the next request', async () => {
    const { rerender } = renderHook(({ id }) => useAutoOpenDiffReview(id), {
      initialProps: { id: 'toolu_1' },
    });
    await waitFor(() => expect(openDiffReview).toHaveBeenCalledTimes(1));

    rerender({ id: 'toolu_2' });

    await waitFor(() => expect(openDiffReview).toHaveBeenCalledWith('toolu_2'));
  });

  it('opens nothing before a request arrives', async () => {
    renderHook(() => useAutoOpenDiffReview(undefined));

    await settle();
    expect(openDiffReview).not.toHaveBeenCalled();
  });
});
