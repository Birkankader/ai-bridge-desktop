import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ComponentProps } from 'react';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { SessionMetaDto } from '@/dto';
import type { ChildSessionRow } from '@/shared';
import { RailChatList } from '../RailChatList';
import { RailPinnedChats, pinnedRows } from '../RailPinnedChats';
import { pinPlace, type PinPlace, type SessionMarks } from '../useSessionMarks';

const hoisted = vi.hoisted(() => ({ rename: vi.fn(), destroy: vi.fn(), openSession: vi.fn(), confirm: vi.fn(), toast: vi.fn(), toastError: vi.fn(), children: [] as ChildSessionRow[] }));

vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContextOrNull: () => ({ send: vi.fn(async () => ({ sessions: hoisted.children })), subscribe: vi.fn(() => () => {}), isConnected: true }),
}));
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => ({ sessions: { rename: hoisted.rename, destroy: hoisted.destroy } }) }));
vi.mock('@/adapters', () => ({ getAdapter: () => ({ openSession: hoisted.openSession }) }));
vi.mock('@/components/ConfirmDialog/useConfirmDialog', () => ({ useConfirmDialog: () => ({ confirmDialog: null, confirm: hoisted.confirm }) }));
vi.mock('react-hot-toast', () => ({ default: Object.assign(hoisted.toast, { error: hoisted.toastError, dismiss: vi.fn() }) }));

beforeEach(() => {
  vi.clearAllMocks();
  hoisted.children = [];
  hoisted.rename.mockResolvedValue(undefined);
  hoisted.destroy.mockResolvedValue(undefined);
  hoisted.openSession.mockResolvedValue(undefined);
  hoisted.confirm.mockResolvedValue(true);
});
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
    const turkish = marks(['s1'], { s1: { workingDir: 'D:/code/app', title: 'İzin akışı' } });
    expect(pinnedRows(turkish, 'izin akisi').map(row => row.id)).toEqual(['s1']);
    expect(pinnedRows(marks(['s1']), '')).toEqual([]);
  });

  it('lists those of a place the search found itself, whatever their title', () => {
    const given = marks(['s2', 's1'], places);
    const ofSite = (place: PinPlace) => place.workingDir === '/home/me/site';
    expect(pinnedRows(given, 'site', undefined, ofSite).map(row => row.id)).toEqual(['s2']);
    expect(pinnedRows(given, 'site', place => !ofSite(place), ofSite)).toEqual([]);
  });

  it('leaves out the pinned chats that belong to the other side of the rail', () => {
    const given = marks(['s2', 's1'], places);
    expect(pinnedRows(given, '', place => place.workingDir === 'D:/code/app').map(row => row.id)).toEqual(['s1']);
    expect(pinnedRows(given, '', () => false)).toEqual([]);
  });

  function group(given: SessionMarks, over: Partial<ComponentProps<typeof RailPinnedChats>> = {}) {
    return (
      <MemoryRouter initialEntries={['/sessions/new?workingDir=%2Fother']}>
        <Where />
        <RailPinnedChats marks={given} query="" currentSessionId={null} tabStopId={null} statusOf={() => null} onFocusRow={vi.fn()} onNavigate={vi.fn()} {...over} />
      </MemoryRouter>
    );
  }
  const rowsOf = () => Array.from(screen.getByRole('region', { name: 'Pinned' }).querySelectorAll<HTMLElement>('[data-rail-session]'));
  const choose = (title: string, item: string) => {
    fireEvent.click(screen.getByRole('button', { name: `More actions: ${title}` }));
    fireEvent.click(screen.getByRole('menuitem', { name: item }));
  };

  it('draws nothing with no pinned chat, and opens a chat where it lives', () => {
    const onNavigate = vi.fn();
    const { rerender } = render(group(marks([])));
    expect(screen.queryByRole('region', { name: 'Pinned' })).toBeNull();

    const given = marks(['s1', 's2'], places);
    rerender(group(given, { currentSessionId: 's1', onNavigate }));
    const rows = rowsOf();
    expect(rows.map(row => row.getAttribute('data-rail-session'))).toEqual(['s1', 's2']);
    expect(rows[0].getAttribute('aria-current')).toBe('page');
    // The folder's own name beside the title says which project the chat is in.
    expect(rows[1].textContent).toContain('Landing page');
    expect(rows[1].textContent).toContain('site');
    expect(rows[1].getAttribute('title')).toContain('/home/me/site');
    // The heading says that they are pinned; the rows do not say it again.
    expect(document.querySelector('[data-rail-pinned]')).toBeNull();

    fireEvent.click(rows[1]);
    const where = new URL(`http://x${screen.getByTestId('where').textContent}`);
    expect(where.pathname).toBe('/sessions/s2');
    expect(where.searchParams.get('workingDir')).toBe('/home/me/site');
    expect(where.searchParams.get('workspace')).toBe('ws-1');
    expect(onNavigate).toHaveBeenCalledTimes(1);

    choose('Fix login', 'Unpin chat');
    expect(given.setPinned).toHaveBeenCalledWith('s1', false);
  });

  it('has the menu of every other chat, and each item works in the folder the chat is in', async () => {
    const given = marks(['s1', 's2'], places);
    const onOpenChatDeleted = vi.fn();
    render(group(given, { currentSessionId: 's2', onOpenChatDeleted }));

    fireEvent.click(screen.getByRole('button', { name: 'More actions: Landing page' }));
    expect(screen.getAllByRole('menuitem').map(item => item.textContent)).toEqual([
      'Open in new window', 'Unpin chat', 'Archive', 'Copy title', 'Rename chat', 'Delete chat',
    ]);
    fireEvent.click(screen.getByRole('menuitem', { name: 'Open in new window' }));
    expect(hoisted.openSession).toHaveBeenCalledWith('s2', '/home/me/site');

    // The title kept with the pin follows, whatever else the rail has loaded.
    choose('Landing page', 'Rename chat');
    const field = screen.getByRole('textbox', { name: 'Rename chat' });
    fireEvent.change(field, { target: { value: 'Front page' } });
    fireEvent.keyDown(field, { key: 'Enter' });
    await waitFor(() => expect(given.setPinned).toHaveBeenCalledWith('s2', true, { workingDir: '/home/me/site', title: 'Front page', workspace: 'ws-1' }));
    expect(hoisted.rename).toHaveBeenCalledWith('s2', 'Front page', '/home/me/site');

    hoisted.confirm.mockResolvedValueOnce(false);
    choose('Fix login', 'Delete chat');
    await waitFor(() => expect(hoisted.confirm).toHaveBeenCalledTimes(1));
    expect(hoisted.destroy).not.toHaveBeenCalled();
    choose('Landing page', 'Delete chat');
    await waitFor(() => expect(given.setPinned).toHaveBeenCalledWith('s2', false));
    expect(hoisted.destroy).toHaveBeenCalledWith('s2', '/home/me/site');
    expect(onOpenChatDeleted).toHaveBeenCalledTimes(1);
  });

  it('keeps the pin when the chat cannot be renamed or deleted, and says why', async () => {
    const given = marks(['s1'], places);
    hoisted.destroy.mockRejectedValueOnce(new Error('The chat is at work'));
    render(group(given));
    choose('Fix login', 'Delete chat');
    await waitFor(() => expect(hoisted.toastError).toHaveBeenCalledWith('The chat is at work'));
    expect(given.setPinned).not.toHaveBeenCalled();

    hoisted.rename.mockRejectedValueOnce(new Error('The name could not be saved'));
    choose('Fix login', 'Rename chat');
    const field = screen.getByRole('textbox', { name: 'Rename chat' });
    fireEvent.change(field, { target: { value: 'Sign-in' } });
    fireEvent.keyDown(field, { key: 'Enter' });
    await waitFor(() => expect(hoisted.toastError).toHaveBeenCalledWith('The name could not be saved'));
    expect(given.setPinned).not.toHaveBeenCalled();
  });

  it('opens a chat that a pinned one started in the folder and workspace of that one', async () => {
    hoisted.children = [
      { id: 'dev', kind: 'native', parentSessionId: 's2', title: 'Develop', status: 'completed' },
      { id: 'look', kind: 'claude', parentSessionId: 's2', title: 'Look around', status: 'completed' },
    ];
    const onOpen = vi.fn();
    const onNavigate = vi.fn();
    render(group(marks(['s2'], places), { currentSessionId: 's2', childChats: { parentOfOpenChat: null, onOpen }, onNavigate }));
    fireEvent.click(await screen.findByRole('button', { name: /Develop/ }));
    const where = new URL(`http://x${screen.getByTestId('where').textContent}`);
    expect(where.pathname).toBe('/sessions/dev');
    expect(where.searchParams.get('workingDir')).toBe('/home/me/site');
    expect(where.searchParams.get('workspace')).toBe('ws-1');
    expect(onNavigate).toHaveBeenCalledTimes(1);
    expect(onOpen).not.toHaveBeenCalled();
    // A subagent of another agent has a transcript to read and no chat to go to.
    fireEvent.click(screen.getByRole('button', { name: /Look around/ }));
    expect(onOpen).toHaveBeenCalledExactlyOnceWith(hoisted.children[1], '/home/me/site');
  });

  it('says what it knows of a chat this window has loaded, and nothing it would have to guess', () => {
    const given = { ...marks(['s1', 's2'], places), isUnread: (_id: string, at: Date | undefined) => at !== undefined };
    const loaded = Object.assign(chat('s1', 'Fix login'), { harness: 'opencode' });
    render(group(given, { known: [loaded, chat('s9')], agentLabelOf: () => 'OpenCode', nameOf: place => (place.workspace ? 'My site' : undefined) }));
    const [first, second] = rowsOf();
    expect(first.querySelector('[data-rail-agent]')).not.toBeNull();
    expect(first.querySelector('[data-rail-unread]')).not.toBeNull();
    expect(first.querySelector('[data-rail-origin]')).toBeNull();
    // Of a chat of another place the pin knows its title and its folder.
    expect(second.querySelector('[data-rail-agent]')).toBeNull();
    expect(second.querySelector('[data-rail-unread]')).toBeNull();
    expect(second.querySelector('[data-rail-origin]')?.textContent).toBe('My site');
  });

  it('gives the keyboard to the row that stays when one is unpinned', async () => {
    const given = marks(['s1', 's2'], places);
    render(group(given));
    choose('Fix login', 'Unpin chat');
    await waitFor(() => expect(rowsOf()[1]).toHaveFocus());
  });

  it('gives the keyboard to the row that stays when one is deleted, and takes it from nowhere else', async () => {
    const all = { ...places, s3: { workingDir: 'D:/code/app', title: 'Release notes' } };
    const { rerender } = render(<><input aria-label="Message" />{group(marks(['s1', 's2', 's3'], all))}</>);
    const without = (...pinned: string[]) => rerender(<><input aria-label="Message" />{group(marks(pinned, all))}</>);
    choose('Landing page', 'Delete chat');
    await waitFor(() => expect(hoisted.destroy).toHaveBeenCalledWith('s2', '/home/me/site'));
    // The question is answered and the keyboard is back on the row's button, which goes with the row.
    expect(screen.getByRole('button', { name: 'More actions: Landing page' })).toHaveFocus();
    without('s1', 's3');
    expect(rowsOf()[1]).toHaveFocus();
    // The last row has one above it only.
    without('s1');
    expect(rowsOf()[0]).toHaveFocus();

    // Deleted in another window while the user writes here.
    without('s1', 's2');
    screen.getByRole('textbox', { name: 'Message' }).focus();
    without('s2');
    expect(screen.getByRole('textbox', { name: 'Message' })).toHaveFocus();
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

  it('gives the keyboard to the neighbour when a chat is pinned and leaves the list', async () => {
    const given = marks([]);
    list([chat('a'), chat('b')], given);
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Chat a' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Pin chat' }));
    expect(given.setPinned).toHaveBeenCalledWith('a', true, { workingDir: '/project', title: 'Chat a' });
    await waitFor(() => expect(document.querySelector('[data-rail-session="b"]')).toHaveFocus());
  });

  it('gives the focus back to the chat when its menu was asked for on the row, and to the button when it was not', () => {
    list([chat('a')], marks([]));
    const row = document.querySelector<HTMLElement>('[data-rail-session="a"]')!;
    row.focus();
    fireEvent.contextMenu(row);
    expect(screen.getByRole('menuitem', { name: 'Open in new window' })).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    expect(row).toHaveFocus();

    const more = screen.getByRole('button', { name: 'More actions: Chat a' });
    fireEvent.click(more);
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    expect(more).toHaveFocus();
  });

  it('closes the menu of a chat with a second press on its button', () => {
    list([chat('a')], marks([]));
    const more = screen.getByRole('button', { name: 'More actions: Chat a' });
    for (const press of ['pointerDown', 'click', 'pointerDown', 'click'] as const) fireEvent[press](more);
    expect(screen.queryByRole('menu')).toBeNull();
    expect(more).toHaveAttribute('aria-expanded', 'false');
  });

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
