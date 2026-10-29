import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act, waitFor } from '@testing-library/react';

const sendMock = vi.fn();

vi.mock('@/hooks/useBridge', () => ({
  useBridge: () => ({ send: sendMock }),
}));

import { useInputHistory } from '../useInputHistory';
import { MessageType } from '@/shared';

/** A raw JSONL entry as the backend passes it through, untouched. */
function entry(uuid: string, text: string) {
  return {
    type: 'user',
    uuid,
    permissionMode: 'default',
    message: { role: 'user', content: [{ type: 'text', text }] },
  };
}

function page(entries: ReturnType<typeof entry>[], hasMore = false, oldestUuid?: string) {
  return { status: 'ok', entries, hasMore, oldestUuid: oldestUuid ?? entries[0]?.uuid };
}

function render(
  sessionId: string | null = 's1',
  workingDirectory: string | null = '/w',
  onRecall?: (text: string, draft: string) => boolean,
) {
  return renderHook(() => useInputHistory({ workingDirectory, sessionId, onRecall }));
}

type Rendered = ReturnType<typeof render>['result'];

/** The first Up press of a session is what loads its history. */
async function loadFirstPage(result: Rendered) {
  act(() => { result.current.navigateUp('') });
  await waitFor(() => expect(result.current.isEmpty).toBe(false));
}

describe('useInputHistory', () => {
  it('recalls native prompts directly from owned event records', async () => {
    sendMock.mockResolvedValueOnce({ status: 'ok', hasMore: false, entries: [
      { schemaVersion: 1, runtimeId: 'native', sessionId: 's1', runId: 'run-1', seq: 1,
        timestamp: '2026-10-28T12:00:00Z', event: { type: 'turn_started', messageId: 'native-u', content: 'Native prompt' } },
    ] });
    const { result } = render();
    await loadFirstPage(result);
    let recalled: string | null = null;
    act(() => { recalled = result.current.navigateUp(''); });
    expect(recalled).toBe('Native prompt');
  });
  beforeEach(() => {
    vi.clearAllMocks();
    sendMock.mockResolvedValue(page([]));
  });

  it('asks nothing when a session opens', async () => {
    const { result } = render();
    await act(async () => {});

    expect(sendMock).not.toHaveBeenCalled();
    expect(result.current.isEmpty).toBe(true);
  });

  it('loads on the first Up press and shows the newest prompt once it lands', async () => {
    sendMock.mockResolvedValue(page([entry('u1', 'first'), entry('u2', 'second')]));
    const onRecall = vi.fn(() => true);
    const { result } = render('s1', '/w', onRecall);

    // Nothing is loaded yet, so the press itself has nothing to show.
    act(() => { expect(result.current.navigateUp('draft')).toBeNull() });
    expect(sendMock).toHaveBeenCalledExactlyOnceWith(MessageType.LOAD_PROMPT_HISTORY, {
      workingDir: '/w',
      sessionId: 's1',
      beforeUuid: undefined,
    });

    await waitFor(() => expect(onRecall).toHaveBeenCalledExactlyOnceWith('second', 'draft'));
    expect(result.current.isNavigating).toBe(true);
    // The walk carries on from the prompt that was shown, and Down returns to the draft.
    act(() => { expect(result.current.navigateUp('second')).toBe('first') });
    act(() => { result.current.navigateDown() });
    act(() => { expect(result.current.navigateDown()).toBe('draft') });
    expect(sendMock).toHaveBeenCalledTimes(1);
  });

  it('leaves a composer edited while the page was loading alone', async () => {
    sendMock.mockResolvedValue(page([entry('u1', 'old')]));
    const onRecall = vi.fn(() => false);
    const { result } = render('s1', '/w', onRecall);

    act(() => { result.current.navigateUp('') });

    await waitFor(() => expect(onRecall).toHaveBeenCalled());
    expect(result.current.isNavigating).toBe(false);
    act(() => { expect(result.current.navigateUp('edited')).toBe('old') });
  });

  it('walks the fetched prompts newest first', async () => {
    // The backend sends transcript order (oldest first); Up must start at the newest.
    sendMock.mockResolvedValue(page([entry('u1', 'oldest'), entry('u2', 'newest')]));
    const { result } = render();
    await loadFirstPage(result);

    act(() => { expect(result.current.navigateUp('draft')).toBe('newest') });
    act(() => { expect(result.current.navigateUp('draft')).toBe('oldest') });
    // Nothing older: the key falls through instead of sticking on the last entry.
    act(() => { expect(result.current.navigateUp('draft')).toBeNull() });
  });

  it('restores the draft when walking back down past the newest', async () => {
    sendMock.mockResolvedValue(page([entry('u1', 'sent before')]));
    const { result } = render();
    await loadFirstPage(result);

    act(() => { result.current.navigateUp('half-typed') });
    expect(result.current.isNavigating).toBe(true);

    act(() => { expect(result.current.navigateDown()).toBe('half-typed') });
    expect(result.current.isNavigating).toBe(false);
  });

  it('finds a just-sent prompt without another round trip', async () => {
    sendMock.mockResolvedValue(page([entry('u1', 'from the transcript')]));
    const { result } = render();
    await loadFirstPage(result);
    sendMock.mockClear();

    act(() => { result.current.pushToHistory('just typed') });

    // The CLI has not written it to the transcript yet, so the backend cannot
    // know about it — it has to come from here.
    act(() => { expect(result.current.navigateUp('')).toBe('just typed') });
    act(() => { expect(result.current.navigateUp('')).toBe('from the transcript') });
    expect(sendMock).not.toHaveBeenCalled();
  });

  it('walks prompts sent here first and loads the older ones behind them', async () => {
    // Sent before the first Up press: by the time the page is read the CLI has
    // written the older of the two, but not yet the newest.
    const { result } = render();
    act(() => { result.current.pushToHistory('sent one') });
    act(() => { result.current.pushToHistory('sent two') });
    sendMock.mockResolvedValue(page([entry('u1', 'from before'), entry('u2', 'sent one')]));

    act(() => { expect(result.current.navigateUp('')).toBe('sent two') });
    await waitFor(() => expect(sendMock).toHaveBeenCalledTimes(1));
    await act(async () => {});

    act(() => { expect(result.current.navigateUp('')).toBe('sent one') });
    act(() => { expect(result.current.navigateUp('')).toBe('from before') });
    act(() => { expect(result.current.navigateUp('')).toBeNull() });
  });

  it('resets the walk position without forgetting the prompts', async () => {
    sendMock.mockResolvedValue(page([entry('u1', 'a'), entry('u2', 'b')]));
    const { result } = render();
    await loadFirstPage(result);

    act(() => { result.current.navigateUp('draft') });
    act(() => { result.current.resetHistory() });

    expect(result.current.isNavigating).toBe(false);
    // The next Up starts from the newest again rather than resuming mid-walk.
    act(() => { expect(result.current.navigateUp('')).toBe('b') });
  });

  it('fetches the next page as the walk nears the end of what is loaded', async () => {
    sendMock.mockResolvedValueOnce(page([entry('u1', 'p1'), entry('u2', 'p2')], true, 'u1'));
    const { result } = render();
    await loadFirstPage(result);
    sendMock.mockClear();
    sendMock.mockResolvedValue(page([entry('u0', 'p0')], false, 'u0'));

    act(() => { result.current.navigateUp('') });

    await waitFor(() => expect(sendMock).toHaveBeenCalledWith(MessageType.LOAD_PROMPT_HISTORY, {
      workingDir: '/w',
      sessionId: 's1',
      beforeUuid: 'u1',
    }));
    // The older page appends behind what was already there.
    await waitFor(() => {
      act(() => { result.current.navigateUp('') });
      act(() => { expect(result.current.navigateUp('')).toBe('p0') });
    });
  });

  it('does not page past the end when the backend says there is no more', async () => {
    sendMock.mockResolvedValue(page([entry('u1', 'only')], false, 'u1'));
    const { result } = render();
    await loadFirstPage(result);
    sendMock.mockClear();

    act(() => { result.current.navigateUp('') });

    expect(sendMock).not.toHaveBeenCalled();
  });

  it('drops the previous session prompts when the session changes', async () => {
    sendMock.mockResolvedValue(page([entry('u1', 'from session one')]));
    const { result, rerender } = renderHook(
      ({ sessionId }) => useInputHistory({ workingDirectory: '/w', sessionId }),
      { initialProps: { sessionId: 's1' as string | null } },
    );
    await loadFirstPage(result);

    sendMock.mockResolvedValue(page([]));
    rerender({ sessionId: 's2' });

    expect(result.current.isEmpty).toBe(true);
    act(() => { expect(result.current.navigateUp('')).toBeNull() });
    await waitFor(() => expect(sendMock).toHaveBeenLastCalledWith(MessageType.LOAD_PROMPT_HISTORY, {
      workingDir: '/w',
      sessionId: 's2',
      beforeUuid: undefined,
    }));
  });

  it('keeps the first prompt of a session that was created by sending it', async () => {
    // Sending from an uninitialized session creates the session, so sessionId
    // goes null -> id. Treating that as a switch would discard the very prompt
    // that caused it, and Up would find nothing at all.
    const { result, rerender } = renderHook(
      ({ sessionId }) => useInputHistory({ workingDirectory: '/w', sessionId }),
      { initialProps: { sessionId: null as string | null } },
    );

    act(() => { result.current.pushToHistory('the first thing typed') });
    rerender({ sessionId: 's-new' });

    await waitFor(() => expect(result.current.isEmpty).toBe(false));
    act(() => { expect(result.current.navigateUp('')).toBe('the first thing typed') });
    act(() => { expect(result.current.navigateUp('')).toBeNull() });
    // Nothing to ask the backend for either: the transcript has no prompt this
    // hook does not already hold.
    expect(sendMock).not.toHaveBeenCalled();
  });

  it('requests nothing until there is a session to ask about', () => {
    const { result } = render(null);
    act(() => { expect(result.current.navigateUp('')).toBeNull() });
    expect(sendMock).not.toHaveBeenCalled();
  });

  it('asks again on the next Up press when the backend reports an error', async () => {
    sendMock.mockResolvedValue({ status: 'error', error: 'nope' });
    const { result } = render();

    act(() => { result.current.navigateUp('') });
    await waitFor(() => expect(sendMock).toHaveBeenCalledTimes(1));
    await act(async () => {});
    expect(result.current.isEmpty).toBe(true);

    sendMock.mockResolvedValue(page([entry('u1', 'back again')]));
    await loadFirstPage(result);
    expect(sendMock).toHaveBeenCalledTimes(2);
  });

  it('survives a rejected request', async () => {
    sendMock.mockRejectedValue(new Error('socket closed'));
    const { result } = render();

    act(() => { result.current.navigateUp('') });
    await waitFor(() => expect(sendMock).toHaveBeenCalled());
    expect(result.current.isEmpty).toBe(true);
  });
});
