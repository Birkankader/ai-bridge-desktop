import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, renderHook, screen, waitFor, within } from '@testing-library/react';
import { SessionMetaDto } from '@/dto';
import { MessageType } from '@/shared';
import { RailChatList } from '../RailChatList';
import { isSessionUnread, pinnedFirst, useSessionMarks, type SessionMarks } from '../useSessionMarks';

const bridge = vi.hoisted(() => ({
  current: null as null | {
    send: ReturnType<typeof vi.fn>;
    subscribe: ReturnType<typeof vi.fn>;
    isConnected: boolean;
  },
}));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContextOrNull: () => bridge.current,
}));
const toastError = vi.hoisted(() => vi.fn());
const toast = vi.hoisted(() => vi.fn());
vi.mock('react-hot-toast', () => ({ default: Object.assign(toast, { error: toastError, dismiss: vi.fn() }) }));

const at = (text: string) => new Date(text);

describe('isSessionUnread', () => {
  const seen = { seenSessions: { a: '2026-11-02T10:00:00.000Z' }, seenSince: '2026-11-01T00:00:00.000Z' };

  it('is true when the chat moved after the user last had it on screen', () => {
    expect(isSessionUnread(seen, 'a', at('2026-11-02T10:05:00.000Z'))).toBe(true);
    expect(isSessionUnread(seen, 'a', at('2026-11-02T09:00:00.000Z'))).toBe(false);
  });

  it('does not count the writes right after a turn ended as news', () => {
    expect(isSessionUnread(seen, 'a', at('2026-11-02T10:00:01.500Z'))).toBe(false);
    expect(isSessionUnread(seen, 'a', at('2026-11-02T10:00:03.000Z'))).toBe(true);
  });

  it('reads a chat never opened against the day marks began, so old history stays read', () => {
    expect(isSessionUnread(seen, 'other', at('2026-10-20T00:00:00.000Z'))).toBe(false);
    expect(isSessionUnread(seen, 'other', at('2026-11-01T12:00:00.000Z'))).toBe(true);
  });

  it('claims nothing it cannot know', () => {
    expect(isSessionUnread({}, 'a', at('2026-11-02T10:00:00.000Z'))).toBe(false);
    expect(isSessionUnread(seen, 'a', undefined)).toBe(false);
    expect(isSessionUnread({ seenSessions: { a: 'garbage' } }, 'a', at('2026-11-02T10:00:00.000Z'))).toBe(false);
  });
});

describe('pinnedFirst', () => {
  const chats = [{ id: 'a' }, { id: 'b' }, { id: 'c' }, { id: 'd' }];

  it('puts pinned chats on top and keeps each part in its order', () => {
    expect(pinnedFirst(chats, new Set(['c', 'b'])).map(chat => chat.id)).toEqual(['b', 'c', 'a', 'd']);
  });

  it('hands the same list back when nothing is pinned', () => {
    expect(pinnedFirst(chats, new Set(['elsewhere']))).toBe(chats);
  });
});

describe('the rail row and list', () => {
  function chat(id: string, updatedAt = new Date()): SessionMetaDto {
    return Object.assign(new SessionMetaDto(), { id, title: `Chat ${id}`, updatedAt, createdAt: updatedAt, sessionDir: '/project' });
  }

  function marks(pinned: string[], unread: string[] = [], archived: string[] = []): SessionMarks {
    return {
      pinned: new Set(pinned),
      isUnread: id => unread.includes(id),
      setPinned: vi.fn(),
      markSeen: vi.fn(),
      archived: new Map(archived.map(id => [id, '2026-11-05T10:00:00.000Z'])),
      setArchived: vi.fn(async () => true),
    };
  }

  function list(
    sessions: SessionMetaDto[],
    given: SessionMarks,
    currentSessionId: string | null = null,
    limit = 8,
    extra: { searching?: boolean; statusOf?: (id: string) => 'running' | 'waiting' | null } = {},
  ) {
    bridge.current = { send: vi.fn(async () => ({ sessions: [] })), subscribe: vi.fn(() => () => {}), isConnected: true };
    render(
      <RailChatList
        sessions={sessions}
        limit={limit}
        onLimitChange={vi.fn()}
        hasMore={false}
        onLoadMore={vi.fn()}
        currentSessionId={currentSessionId}
        tabStopId={sessions[0]?.id ?? null}
        statusOf={extra.statusOf ?? (() => null)}
        onFocusRow={vi.fn()}
        onSelect={vi.fn()}
        onOpenInNewWindow={vi.fn()}
        onRename={vi.fn()}
        onDelete={vi.fn()}
        empty={null}
        marks={given}
        searching={extra.searching}
        children={{ workingDirOf: () => '/project', parentOfOpenChat: null, onOpen: vi.fn() }}
      />,
    );
  }

  const titles = () => screen.getAllByRole('button', { name: /^Chat / }).map(row => row.textContent?.match(/Chat \w+/)?.[0]);

  it('keeps a pinned chat on top of its environment', () => {
    list([chat('a'), chat('b'), chat('c')], marks(['c']));
    expect(titles()).toEqual(['Chat c', 'Chat a', 'Chat b']);
    expect(document.querySelectorAll('[data-rail-pinned]')).toHaveLength(1);
  });

  it('shows a pinned chat past the row limit', () => {
    list([chat('a'), chat('b'), chat('c')], marks(['c']), null, 1);
    expect(titles()).toContain('Chat c');
  });

  it('draws the unread dot, but not on the chat that is open', () => {
    list([chat('a'), chat('b')], marks([], ['a', 'b']), 'b');
    const dots = document.querySelectorAll('[data-rail-unread]');
    expect(dots).toHaveLength(1);
    expect(dots[0].closest('[data-session-row], li, div')?.textContent).toContain('Chat a');
  });

  it('pins and unpins from the row menu', () => {
    const given = marks(['a']);
    list([chat('a'), chat('b')], given);
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Chat b' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Pin chat' }));
    expect(given.setPinned).toHaveBeenCalledWith('b', true);
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Chat a' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Unpin chat' }));
    expect(given.setPinned).toHaveBeenCalledWith('a', false);
  });

  it('leaves an archived chat off the list', () => {
    list([chat('a'), chat('b'), chat('c')], marks([], [], ['b']));
    expect(titles()).toEqual(['Chat a', 'Chat c']);
  });

  it('keeps an archived chat that is open or at work, with the archive icon', () => {
    list([chat('a'), chat('b'), chat('c')], marks([], [], ['b', 'c']), 'b', 8, { statusOf: id => (id === 'c' ? 'running' : null) });
    expect(titles()).toEqual(['Chat a', 'Chat b', 'Chat cRunning']);
    expect(document.querySelectorAll('[data-rail-archived]')).toHaveLength(2);
  });

  it('lists archived chats while the search has text', () => {
    list([chat('a'), chat('b')], marks([], [], ['b']), null, 8, { searching: true });
    expect(titles()).toEqual(['Chat a', 'Chat b']);
  });

  it('archives and unarchives from the row menu', () => {
    const given = marks([], [], ['b']);
    list([chat('a'), chat('b')], given, 'b');
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Chat a' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Archive' }));
    expect(given.setArchived).toHaveBeenCalledWith('a', true);
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Chat b' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Unarchive' }));
    expect(given.setArchived).toHaveBeenCalledWith('b', false);
  });

  it.each([[['b', 'a', 'c'], true], [[], false]])('takes an archive back from its toast, the pin of a pinned chat and its turn included (%j)', async (pinned, pinsAgain) => {
    toast.mockClear();
    const given = marks(pinned);
    list([chat('a'), chat('b')], given);
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Chat a' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Archive' }));
    await waitFor(() => expect(toast).toHaveBeenCalledTimes(1));
    const message = render(toast.mock.calls[0][0]({ id: 't1' }));
    await act(async () => { fireEvent.click(message.getByRole('button', { name: 'Undo' })); });
    expect(given.setArchived).toHaveBeenLastCalledWith('a', false);
    if (pinsAgain) expect(given.setPinned).toHaveBeenCalledWith('a', true, undefined, ['c']);
    else expect(given.setPinned).not.toHaveBeenCalled();
    // The button that was pressed is gone with its message.
    await waitFor(() => expect(document.activeElement).toHaveAttribute('data-rail-session', 'a'));
  });

  it('offers no pin on an archived chat', () => {
    list([chat('a'), chat('b')], marks([], [], ['b']), 'b');
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Chat a' }));
    expect(screen.getByRole('menuitem', { name: 'Pin chat' })).toBeInTheDocument();
    cleanup();
    list([chat('a'), chat('b')], marks([], [], ['b']), 'b');
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Chat b' }));
    expect(screen.queryByRole('menuitem', { name: 'Pin chat' })).toBeNull();
    expect(screen.getByRole('menuitem', { name: 'Unarchive' })).toBeInTheDocument();
  });

  it('draws nothing without marks', () => {
    list([chat('a')], marks([]));
    expect(document.querySelector('[data-rail-unread]')).toBeNull();
    expect(document.querySelector('[data-rail-pinned]')).toBeNull();
  });
});

describe('useSessionMarks', () => {
  afterEach(() => {
    cleanup();
    bridge.current = null;
    toastError.mockClear();
  });

  function connect(answer: unknown = {}) {
    const listeners = new Map<string, (message: { payload: unknown }) => void>();
    bridge.current = {
      send: vi.fn(async (type: string) => (type === MessageType.GET_SESSION_MARKS ? answer : {})),
      subscribe: vi.fn((type: string, listener: (message: { payload: unknown }) => void) => {
        listeners.set(type, listener);
        return () => listeners.delete(type);
      }),
      isConnected: true,
    };
    return listeners;
  }

  it('reads what the core keeps', async () => {
    connect({ pinnedSessions: ['a'], seenSince: '2026-11-01T00:00:00.000Z' });
    const { result } = renderHook(() => useSessionMarks());
    await waitFor(() => expect(result.current.pinned.has('a')).toBe(true));
    expect(result.current.isUnread('b', at('2026-11-02T00:00:00.000Z'))).toBe(true);
  });

  it('pins at once and asks the core to keep it', async () => {
    connect();
    const { result } = renderHook(() => useSessionMarks());
    await act(async () => {
      result.current.setPinned('a', true);
    });
    expect(result.current.pinned.has('a')).toBe(true);
    expect(bridge.current!.send).toHaveBeenCalledWith(MessageType.SET_SESSION_PINNED, { sessionId: 'a', pinned: true });
    await act(async () => {
      result.current.setPinned('a', false);
    });
    expect(result.current.pinned.has('a')).toBe(false);
  });

  it('pins a chat before the first of those it is told that is still pinned, and last when they are gone', async () => {
    connect({ pinnedSessions: ['b', 'c'] });
    const { result } = renderHook(() => useSessionMarks());
    await waitFor(() => expect(result.current.pinned.size).toBe(2));
    await act(async () => { result.current.setPinned('a', true, undefined, ['gone', 'c', 'b']); });
    expect([...result.current.pinned]).toEqual(['b', 'a', 'c']);
    expect(bridge.current!.send).toHaveBeenCalledWith(MessageType.SET_SESSION_PINNED, { sessionId: 'a', pinned: true, before: 'c' });
    await act(async () => { result.current.setPinned('d', true, undefined, ['gone']); });
    expect([...result.current.pinned]).toEqual(['b', 'a', 'c', 'd']);
  });

  it.each([
    ['ab', 'ab', 'abc'], ['ab', 'ba', 'abc'], ['ba', 'ab', 'abc'], ['ba', 'ba', 'abc'], ['ab', 'ba', 'ab'], ['ba', 'ba', 'ab'],
  ])('has two pinned neighbours in their old order again: archived %s, taken back %s, of the pins %s', async (archived, takenBack, pins) => {
    toast.mockClear();
    connect({ pinnedSessions: [...pins] });
    let pinned: string[] = [];
    function Pins() {
      const given = useSessionMarks();
      pinned = [...given.pinned];
      // The group goes with its last chat, and comes back with the first.
      return pinned.length > 0 && (
        <RailChatList
          sessions={[...pins].filter((id) => given.pinned.has(id)).map((id) => Object.assign(new SessionMetaDto(), { id, title: `Chat ${id}`, updatedAt: new Date() }))}
          limit={8}
          onLimitChange={vi.fn()}
          hasMore={false}
          onLoadMore={vi.fn()}
          currentSessionId={null}
          tabStopId={null}
          statusOf={() => null}
          onFocusRow={vi.fn()}
          onSelect={vi.fn()}
          onOpenInNewWindow={vi.fn()}
          onRename={vi.fn()}
          onDelete={vi.fn()}
          empty={null}
          marks={given}
          pinnedGroup
        />
      );
    }
    render(<Pins />);
    await waitFor(() => expect(pinned).toEqual([...pins]));
    const undo = new Map<string, () => Promise<void>>();
    for (const id of archived) {
      fireEvent.click(screen.getByRole('button', { name: `More actions: Chat ${id}` }));
      fireEvent.click(screen.getByRole('menuitem', { name: 'Archive' }));
      await waitFor(() => expect(pinned).not.toContain(id));
      await waitFor(() => expect(toast).toHaveBeenCalledTimes(undo.size + 1));
      const { container } = render(toast.mock.calls[undo.size][0]({ id }));
      undo.set(id, async () => { await act(async () => { fireEvent.click(within(container).getByRole('button', { name: 'Undo' })); }); });
    }
    for (const id of takenBack) await undo.get(id)!();
    expect(pinned).toEqual([...pins]);
  });

  it('marks a chat seen, which takes its dot away', async () => {
    connect({ seenSince: '2026-01-01T00:00:00.000Z' });
    const { result } = renderHook(() => useSessionMarks());
    const updated = new Date(Date.now() - 60_000);
    await waitFor(() => expect(result.current.isUnread('a', updated)).toBe(true));
    await act(async () => {
      result.current.markSeen('a');
    });
    expect(result.current.isUnread('a', updated)).toBe(false);
    expect(bridge.current!.send).toHaveBeenCalledWith(
      MessageType.SET_SESSION_SEEN,
      expect.objectContaining({ sessionId: 'a', seenAt: expect.any(String) }),
    );
  });

  it('follows what another window changed', async () => {
    const listeners = connect();
    const { result } = renderHook(() => useSessionMarks());
    await act(async () => {
      listeners.get(MessageType.SESSION_MARKS_CHANGED)!({ payload: { pinnedSessions: ['z'] } });
    });
    expect(result.current.pinned.has('z')).toBe(true);
  });

  it('archives at once, unpins, and asks the core to keep it', async () => {
    connect({ pinnedSessions: ['a', 'b'], archivedSessions: { z: '2026-11-01T00:00:00.000Z' } });
    const { result } = renderHook(() => useSessionMarks());
    await waitFor(() => expect(result.current.pinned.has('a')).toBe(true));
    expect(result.current.archived.has('z')).toBe(true);
    await act(async () => {
      result.current.setArchived('a', true);
    });
    expect(result.current.archived.has('a')).toBe(true);
    expect(result.current.pinned.has('a')).toBe(false);
    expect(result.current.pinned.has('b')).toBe(true);
    expect(bridge.current!.send).toHaveBeenCalledWith(MessageType.SET_SESSION_ARCHIVED, { sessionId: 'a', archived: true });
    await act(async () => {
      result.current.setArchived('a', false);
    });
    expect(result.current.archived.has('a')).toBe(false);
    expect(bridge.current!.send).toHaveBeenCalledWith(MessageType.SET_SESSION_ARCHIVED, { sessionId: 'a', archived: false });
  });

  it('says so when the core could not keep an archive, and takes the chat back', async () => {
    const listeners = connect({ archivedSessions: {} });
    bridge.current!.send.mockImplementation(async (type: string) => {
      if (type === MessageType.SET_SESSION_ARCHIVED) return { status: 'error' };
      return {};
    });
    const { result } = renderHook(() => useSessionMarks());
    await act(async () => {
      result.current.setArchived('a', true);
    });
    await waitFor(() => expect(toastError).toHaveBeenCalledTimes(1));
    // The core answers a failed write with the marks as they are saved: the chat is not archived.
    await act(async () => {
      listeners.get(MessageType.SESSION_MARKS_CHANGED)!({ payload: { archivedSessions: {} } });
    });
    expect(result.current.archived.has('a')).toBe(false);
  });

  it('says so when the request itself fails', async () => {
    connect();
    bridge.current!.send.mockRejectedValue(new Error('gone'));
    const { result } = renderHook(() => useSessionMarks());
    await act(async () => {
      result.current.setArchived('a', true);
    });
    await waitFor(() => expect(toastError).toHaveBeenCalled());
  });

  it('follows an archive another window made', async () => {
    const listeners = connect();
    const { result } = renderHook(() => useSessionMarks());
    await act(async () => {
      listeners.get(MessageType.SESSION_MARKS_CHANGED)!({ payload: { archivedSessions: { q: '2026-11-05T00:00:00.000Z' } } });
    });
    expect(result.current.archived.get('q')).toBe('2026-11-05T00:00:00.000Z');
  });

  it('works without a bridge: nothing pinned, nothing unread', () => {
    const { result } = renderHook(() => useSessionMarks());
    expect(result.current.pinned.size).toBe(0);
    expect(() => result.current.markSeen('a')).not.toThrow();
  });
});
