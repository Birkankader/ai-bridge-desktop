import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { SessionMetaDto } from '@/dto';
import { RailChatList } from '../RailChatList';
import { RailPinnedChats, pinnedRows } from '../RailPinnedChats';
import { pinPlace, type PinPlace, type SessionMarks } from '../useSessionMarks';

vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContextOrNull: () => ({ send: vi.fn(async () => ({ sessions: [] })), subscribe: vi.fn(() => () => {}), isConnected: true }),
}));

afterEach(cleanup);

function marks(pinned: string[], places: Record<string, PinPlace> = {}): SessionMarks {
  return {
    pinned: new Set(pinned),
    places: new Map(Object.entries(places)),
    isUnread: () => false,
    setPinned: vi.fn(),
    markSeen: vi.fn(),
    archived: new Map(),
    setArchived: vi.fn(),
  };
}

function chat(id: string, title = `Chat ${id}`): SessionMetaDto {
  const now = new Date();
  return Object.assign(new SessionMetaDto(), { id, title, updatedAt: now, createdAt: now, sessionDir: '/project' });
}

function Where() {
  const location = useLocation();
  return <p data-testid="where">{location.pathname + location.search}</p>;
}

describe('the pinned chats at the top of the rail', () => {
  const places = {
    s1: { workingDir: 'D:/code/app', title: 'Fix login' },
    s2: { workingDir: '/home/me/site', title: 'Landing page', workspace: 'ws-1' },
  };

  it('lists the pinned chats whose place is known, in pinning order, narrowed by the search', () => {
    const given = marks(['s2', 'old', 's1'], places);
    expect(pinnedRows(given, '').map(row => row.id)).toEqual(['s2', 's1']);
    expect(pinnedRows(given, 'LOGIN').map(row => row.id)).toEqual(['s1']);
    expect(pinnedRows(marks(['s1']), '')).toEqual([]);
  });

  it('leaves out the pinned chats that belong to the other side of the rail', () => {
    const given = marks(['s2', 's1'], places);
    expect(pinnedRows(given, '', place => place.workingDir === 'D:/code/app').map(row => row.id)).toEqual(['s1']);
    expect(pinnedRows(given, '', () => false)).toEqual([]);
  });

  it('draws nothing with no pinned chat, and opens a chat where it lives', () => {
    const onNavigate = vi.fn();
    const { rerender } = render(
      <MemoryRouter initialEntries={['/sessions/new?workingDir=%2Fother']}>
        <Where />
        <RailPinnedChats marks={marks([])} query="" currentSessionId={null} statusOf={() => null} onNavigate={onNavigate} />
      </MemoryRouter>,
    );
    expect(screen.queryByRole('region', { name: 'Pinned' })).toBeNull();

    const given = marks(['s1', 's2'], places);
    rerender(
      <MemoryRouter initialEntries={['/sessions/new?workingDir=%2Fother']}>
        <Where />
        <RailPinnedChats marks={given} query="" currentSessionId="s1" statusOf={() => null} onNavigate={onNavigate} />
      </MemoryRouter>,
    );
    const group = screen.getByRole('region', { name: 'Pinned' });
    const rows = Array.from(group.querySelectorAll('[data-rail-pinned-chat]'));
    expect(rows.map(row => row.getAttribute('data-rail-pinned-chat'))).toEqual(['s1', 's2']);
    expect(rows[0].getAttribute('aria-current')).toBe('page');
    // The folder's own name beside the title says which project the chat is in.
    expect(rows[1].textContent).toContain('Landing page');
    expect(rows[1].textContent).toContain('site');

    fireEvent.click(rows[1]);
    const where = new URL(`http://x${screen.getByTestId('where').textContent}`);
    expect(where.pathname).toBe('/sessions/s2');
    expect(where.searchParams.get('workingDir')).toBe('/home/me/site');
    expect(where.searchParams.get('workspace')).toBe('ws-1');
    expect(onNavigate).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Unpin chat: Fix login' }));
    expect(given.setPinned).toHaveBeenCalledWith('s1', false);
  });
});

describe('an environment list under the pinned group', () => {
  const placeOf = (session: SessionMetaDto) => pinPlace(session.sessionDir, session.title, null);

  function list(sessions: SessionMetaDto[], given: SessionMarks, withPlaces = true) {
    render(
      <RailChatList
        sessions={sessions}
        limit={8}
        onLimitChange={vi.fn()}
        hasMore={false}
        onLoadMore={vi.fn()}
        currentSessionId={null}
        tabStopId={sessions[0]?.id ?? null}
        statusOf={() => null}
        onFocusRow={vi.fn()}
        onSelect={vi.fn()}
        onOpenInNewWindow={vi.fn()}
        onRename={vi.fn()}
        onDelete={vi.fn()}
        empty={null}
        marks={given}
        placeOf={withPlaces ? placeOf : undefined}
      />,
    );
  }
  const titles = () => screen.getAllByRole('button', { name: /^Chat / }).map(row => row.textContent?.match(/Chat \w+/)?.[0]);

  it('leaves out a pinned chat that the group above shows', () => {
    const given = marks(['b'], { b: { workingDir: '/project', title: 'Chat b' } });
    list([chat('a'), chat('b'), chat('c')], given);
    expect(titles()).toEqual(['Chat a', 'Chat c']);
    // Its place is the one the core has: nothing is told again.
    expect(given.setPinned).not.toHaveBeenCalled();
  });

  it('tells the core where a chat pinned without a place is, once, and keeps it listed until then', () => {
    const given = marks(['b']);
    list([chat('a'), chat('b')], given);
    expect(titles()).toEqual(['Chat b', 'Chat a']);
    expect(given.setPinned).toHaveBeenCalledTimes(1);
    expect(given.setPinned).toHaveBeenCalledWith('b', true, { workingDir: '/project', title: 'Chat b' });
  });

  it('tells the core a pinned chat was renamed', () => {
    const given = marks(['b'], { b: { workingDir: '/project', title: 'Old name' } });
    list([chat('b', 'Chat renamed')], given);
    expect(given.setPinned).toHaveBeenCalledWith('b', true, { workingDir: '/project', title: 'Chat renamed' });
  });

  it('pins with the place, and a list that knows no places behaves as before', () => {
    expect(pinPlace('  /p  ', '  ', '')).toEqual({ workingDir: '/p' });
    expect(pinPlace(null, 'x')).toBeNull();
    const given = marks(['b'], { b: { workingDir: '/project', title: 'Chat b' } });
    list([chat('a'), chat('b')], given, false);
    expect(titles()).toEqual(['Chat b', 'Chat a']);
    expect(given.setPinned).not.toHaveBeenCalled();
  });
});
