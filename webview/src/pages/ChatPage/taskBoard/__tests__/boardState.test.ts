import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { NativeTaskGroup } from '@/shared';
import { nativeGroup } from '@/__tests__/nativeDelegationFixtures';
import {
  autoOpenBoard, BOARD_DEFAULT_PX, BOARD_MAX_PX, BOARD_MIN_PX, clampBoardWidth, CLOSED_CHATS_KEPT, isClosedInChat,
  persistBoardWidth, readBoardWidth, resetBoardStateForTests, setBoardOpen, takeBoardFocusRequest, toggleBoard, useBoardOpen,
} from '../boardState';
import { useAutoOpenBoard } from '../useAutoOpenBoard';

const windowLabel = vi.hoisted(() => ({ value: 'main' }));
vi.mock('@/api/bridge/resolvePanelId', () => ({ resolvePanelId: () => windowLabel.value }));

beforeEach(() => {
  window.localStorage.clear();
  windowLabel.value = 'main';
  resetBoardStateForTests();
});

describe('task board state', () => {
  it('remembers open and width per window', () => {
    setBoardOpen(true, 'chat');
    persistBoardWidth(420);
    expect(window.localStorage.getItem('aibridge:taskBoard:open:main')).toBe('1');
    expect(readBoardWidth()).toBe(420);

    windowLabel.value = 'second';
    resetBoardStateForTests();
    const { result } = renderHook(() => useBoardOpen());
    expect(result.current).toBe(false);
    expect(readBoardWidth()).toBe(BOARD_DEFAULT_PX);

    windowLabel.value = 'main';
    resetBoardStateForTests();
    expect(renderHook(() => useBoardOpen()).result.current).toBe(true);
  });

  it('keeps the width between its bounds', () => {
    expect(clampBoardWidth(10)).toBe(BOARD_MIN_PX);
    expect(clampBoardWidth(10_000)).toBe(BOARD_MAX_PX);
    expect(clampBoardWidth(Number.NaN)).toBe(BOARD_DEFAULT_PX);
    window.localStorage.setItem('aibridge:taskBoard:width:main', 'wide');
    expect(readBoardWidth()).toBe(BOARD_DEFAULT_PX);
  });

  it('opens by itself once a run, and never again in a chat where the user closed it', () => {
    const { result } = renderHook(() => useBoardOpen());
    act(() => { expect(autoOpenBoard('chat', 'run-1')).toBe(true); });
    expect(result.current).toBe(true);
    // Work starting takes no focus; only the user's own opening does.
    expect(takeBoardFocusRequest()).toBe(false);

    act(() => setBoardOpen(false, 'chat'));
    expect(isClosedInChat('chat')).toBe(true);
    act(() => { expect(autoOpenBoard('chat', 'run-2')).toBe(false); });
    expect(result.current).toBe(false);
    // Another chat is not affected.
    act(() => { expect(autoOpenBoard('other', 'run-3')).toBe(true); });
    act(() => setBoardOpen(false, 'other'));
    // The same run never opens it twice.
    act(() => { expect(autoOpenBoard('other', 'run-3')).toBe(false); });

    // Opening it by hand lets work open it again in that chat.
    act(() => toggleBoard('chat'));
    expect(result.current).toBe(true);
    expect(takeBoardFocusRequest()).toBe(true);
    expect(takeBoardFocusRequest()).toBe(false);
    expect(isClosedInChat('chat')).toBe(false);
  });

  it('forgets the oldest chats first and survives a broken list', () => {
    for (let index = 0; index <= CLOSED_CHATS_KEPT; index++) setBoardOpen(false, `chat-${index}`);
    expect(isClosedInChat('chat-0')).toBe(false);
    expect(isClosedInChat(`chat-${CLOSED_CHATS_KEPT}`)).toBe(true);
    window.localStorage.setItem('aibridge:taskBoard:closedChats', '{not json');
    expect(isClosedInChat('chat-1')).toBe(false);
    act(() => { expect(autoOpenBoard('chat-1', 'run')).toBe(true); });
  });

  it('opens for a live run with tasks, not for a finished one loaded later', () => {
    const live: NativeTaskGroup = nativeGroup({ status: 'running' });
    const finished: NativeTaskGroup = nativeGroup({ status: 'completed', rootRunId: 'old-run' });
    const open = renderHook(() => useBoardOpen());
    renderHook(() => useAutoOpenBoard('chat', finished));
    expect(open.result.current).toBe(false);
    renderHook(() => useAutoOpenBoard('chat', { ...live, tasks: [] }));
    expect(open.result.current).toBe(false);
    renderHook(() => useAutoOpenBoard('chat', live));
    expect(open.result.current).toBe(true);
  });
});
