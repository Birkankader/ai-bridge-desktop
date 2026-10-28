import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, fireEvent, within, act } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import type { ReactNode } from 'react';
import { SessionMetaDto } from '@/dto';
import { Route } from '@/router/routes';
import { OPEN_SESSION_DROPDOWN_EVENT } from '@/commandPalette/sections/context/items';
import { AppShellContext, SessionActivityContext, type AppShellValue } from '../AppShellContext';
import type { ProjectsList } from '@/hooks/useProjectsList';
import { _resetRuntimeCache } from '@/config/environment';

// ---------------------------------------------------------------------------
// What the rail reads: the session context, the stream flag, the working
// directory, the adapter and the settings opener. The project switcher is the
// working-directory dropdown, which has its own suite, so it is a stub here.
// ---------------------------------------------------------------------------

// The rail groups chats by calendar day ("Today", "Yesterday") and writes their ages ("3h") against the
// clock. Fixtures built from the machine's clock (`3 hours ago`) land in another group when the test
// runs shortly after midnight, or between 03:00 and 04:48 (where 1.2 days ago is two midnights back).
// So the test runs on a fixed midday, and only `Date` is faked: timers, promises and the DOM stay real.
const MIDDAY = new Date(2026, 5, 15, 12, 0, 0);

const hours = (n: number) => new Date(Date.now() - n * 3600_000);
const days = (n: number) => hours(n * 24);

function session(id: string, title: string, updatedAt: Date, sessionDir?: string): SessionMetaDto {
  return Object.assign(new SessionMetaDto(), {
    id, title, updatedAt, createdAt: updatedAt, messageCount: 2, isSidechain: false, ...(sessionDir ? { sessionDir } : {}),
  });
}

const switchSession = vi.fn();
const resetToNewSession = vi.fn();
const renameSession = vi.fn().mockResolvedValue(undefined);
const deleteSession = vi.fn().mockResolvedValue(undefined);
const openSession = vi.fn().mockResolvedValue(undefined);
const openSettingsAt = vi.fn().mockResolvedValue(undefined);
let sessionCtx: Record<string, unknown>;
let streaming = false;
let dirCtx: { workingDirectory: string | null; rootDir: string | null };

vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => sessionCtx }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ isStreaming: streaming }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => dirCtx, useWorkingDir: () => dirCtx }));
vi.mock('@/adapters', () => ({ getAdapter: () => ({ openSession }) }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: (route: unknown) => openSettingsAt(route) }));
vi.mock('@/pages/ChatPage/SessionHeader/WorkingDirDropdown', () => ({
  WorkingDirDropdown: ({ label, hint }: { label?: string; hint?: string }) => (
    <button type="button" data-testid="project-switcher">{label} | {hint}</button>
  ),
}));
// The confirmation dialog is the dropdown's own; its answer is the test's to give.
const confirmAnswer = vi.fn().mockResolvedValue(true);
vi.mock('@/components/ConfirmDialog/useConfirmDialog', () => ({
  useConfirmDialog: () => ({ confirmDialog: <div data-testid="confirm-host" />, confirm: confirmAnswer }),
}));

import { SessionRail } from '../SessionRail';

const emptyProjects: ProjectsList = {
  projects: [], setProjects: vi.fn(), homeDir: null, userName: null, favoritePaths: [], setFavoritePaths: vi.fn(),
  projectMeta: [], setProjectMeta: vi.fn(), isLoading: false, loadFailed: false,
};

function shellValue(over: Partial<AppShellValue> = {}): AppShellValue {
  return {
    railVisible: true, narrow: false, toggleRail: vi.fn(), showRail: vi.fn(), hideRail: vi.fn(),
    railId: 'rail', projects: emptyProjects, ...over,
  };
}

/** A chat's row. Its name is its title and its second line ("3h", "Waiting for you"), so match the start. */
function row(title: string): HTMLElement {
  return screen.getByRole('button', { name: new RegExp(`^${title}`) });
}

function renderRail(over: Partial<AppShellValue> = {}, waiting = false, wrap?: (children: ReactNode) => ReactNode) {
  const value = shellValue(over);
  const tree = (
    <MemoryRouter>
      <AppShellContext.Provider value={value}>
        <SessionActivityContext.Provider value={{ waiting, setWaiting: vi.fn() }}>
          <SessionRail />
        </SessionActivityContext.Provider>
      </AppShellContext.Provider>
    </MemoryRouter>
  );
  render(wrap ? wrap(tree) : tree);
  return value;
}

// The runtime the page is in: a browser tab unless the desktop host's marker is set.
const markers = () => window as unknown as { __TAURI_INTERNALS__?: unknown };
afterEach(() => {
  vi.useRealTimers();
  delete markers().__TAURI_INTERNALS__;
  _resetRuntimeCache();
});

beforeEach(() => {
  vi.useFakeTimers({ now: MIDDAY, toFake: ['Date'] });
  vi.clearAllMocks();
  streaming = false;
  dirCtx = { workingDirectory: '/home/me/ai-bridge', rootDir: '/home/me/ai-bridge' };
  sessionCtx = {
    sessions: [
      session('s1', 'Search should rank short labels first', hours(0.2)),
      session('s2', 'Tauri shell', hours(3)),
      session('s3', 'Image proxy', days(1.2)),
      session('s4', 'Release notes', days(20)),
    ],
    currentSessionId: 's2',
    isLoading: false,
    sessionsServiceError: null,
    switchSession, resetToNewSession, renameSession, deleteSession,
    loadMoreSessions: vi.fn(), loadAllSessions: vi.fn(), hasMoreSessions: false,
  };
});

describe('SessionRail — the current project\'s chats', () => {
  it('is a labelled navigation landmark holding the chats under date headings', () => {
    renderRail();
    const nav = screen.getByRole('navigation', { name: 'Chats' });
    for (const heading of ['Today', 'Yesterday', 'Past month']) {
      expect(within(nav).getByRole('heading', { name: heading })).toBeInTheDocument();
    }
    expect(within(nav).getByText('Search should rank short labels first')).toBeInTheDocument();
    expect(within(nav).getByText('Release notes')).toBeInTheDocument();
  });

  it('marks the current chat and only that one', () => {
    renderRail();
    expect(row('Tauri shell')).toHaveAttribute('aria-current', 'page');
    expect(row('Image proxy')).not.toHaveAttribute('aria-current');
  });

  it('loads a chat in this window on click, exactly as picking it in the dropdown does', () => {
    renderRail();
    fireEvent.click(row('Image proxy'));
    expect(switchSession).toHaveBeenCalledWith('s3');
    expect(openSession).not.toHaveBeenCalled();
  });

  it.each([
    ['ctrl', { ctrlKey: true }],
    ['meta', { metaKey: true }],
    ['shift', { shiftKey: true }],
  ])('opens it in a new window on %s-click', (_name, modifier) => {
    renderRail();
    fireEvent.click(row('Image proxy'), modifier);
    expect(openSession).toHaveBeenCalledWith('s3');
    expect(switchSession).not.toHaveBeenCalled();
  });

  it('opens it in a new window on a middle click', () => {
    renderRail();
    fireEvent(row('Image proxy'), new MouseEvent('auxclick', { bubbles: true, cancelable: true, button: 1 }));
    expect(openSession).toHaveBeenCalledWith('s3');
  });

  it('offers a new window, rename and delete in the row menu, from the keyboard-reachable button', () => {
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Image proxy' }));
    const menu = screen.getByRole('menu', { name: 'Image proxy' });
    expect(within(menu).getAllByRole('menuitem').map((i) => i.textContent)).toEqual([
      'Open in new window', 'Rename session', 'Delete session',
    ]);

    fireEvent.click(within(menu).getByRole('menuitem', { name: 'Open in new window' }));
    expect(openSession).toHaveBeenCalledWith('s3');
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });

  it('opens the same menu on right click and keeps the app-wide text menu from opening over it', () => {
    renderRail();
    const event = new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 40, clientY: 60 });
    row('Image proxy').dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
    return screen.findByRole('menu', { name: 'Image proxy' });
  });

  it('renames in place: Enter commits the new title, Escape leaves it alone', () => {
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Image proxy' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename session' }));
    const input = screen.getByRole('textbox', { name: 'Rename session' });
    fireEvent.change(input, { target: { value: 'Image proxy, gateway test' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(renameSession).toHaveBeenCalledWith('s3', 'Image proxy, gateway test');

    renameSession.mockClear();
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Release notes' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename session' }));
    const second = screen.getByRole('textbox', { name: 'Rename session' });
    fireEvent.change(second, { target: { value: 'nope' } });
    fireEvent.keyDown(second, { key: 'Escape' });
    expect(renameSession).not.toHaveBeenCalled();
  });

  it('deletes through the dropdown\'s confirmation', async () => {
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Image proxy' }));
    await act(async () => {
      fireEvent.click(screen.getByRole('menuitem', { name: 'Delete session' }));
    });
    expect(confirmAnswer).toHaveBeenCalledTimes(1);
    expect(deleteSession).toHaveBeenCalledWith('s3');
  });

  it('walks the rows with the arrow keys', () => {
    renderRail();
    const first = row('Search should rank short labels first');
    first.focus();
    fireEvent.keyDown(first, { key: 'ArrowDown' });
    expect(row('Tauri shell')).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: 'End' });
    expect(row('Release notes')).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: 'Home' });
    expect(first).toHaveFocus();
  });

  it('says it is loading before it says there are no chats', () => {
    sessionCtx.sessions = [];
    sessionCtx.isLoading = true;
    renderRail();
    expect(screen.getByText('Loading sessions...')).toBeInTheDocument();
    expect(screen.queryByText('No chats in this project yet.')).not.toBeInTheDocument();
  });

  it('says so when the project has no chats', () => {
    sessionCtx.sessions = [];
    renderRail();
    expect(screen.getByText('No chats in this project yet.')).toBeInTheDocument();
  });

  it('asks for the next page of chats when the list is about to run out', () => {
    const loadMoreSessions = vi.fn();
    sessionCtx.hasMoreSessions = true;
    sessionCtx.loadMoreSessions = loadMoreSessions;
    renderRail();
    const list = screen.getByRole('navigation').querySelector('.shell-rail-list') as HTMLElement;
    // jsdom lays nothing out: give the list a height with room left under it.
    Object.defineProperty(list, 'clientHeight', { configurable: true, value: 300 });
    Object.defineProperty(list, 'scrollHeight', { configurable: true, value: 400 });
    fireEvent.scroll(list);
    expect(loadMoreSessions).toHaveBeenCalled();
  });
});

describe('SessionRail — what each chat is doing', () => {
  it('shows the time since each chat was touched, in words a screen reader gets too', () => {
    renderRail();
    expect(within(row('Release notes')).getByText('20d')).toBeInTheDocument();
  });

  it('marks the current chat as waiting for the user with the signal the conversation computes', () => {
    renderRail({}, true);
    expect(within(row('Tauri shell')).getByText('Waiting for you')).toBeInTheDocument();
    // The state is a word as well as a colour.
    expect(within(row('Image proxy')).queryByText('Waiting for you')).toBeNull();
  });

  it('shows the current chat as running while it streams, and waiting wins over running', () => {
    streaming = true;
    renderRail();
    expect(within(row('Tauri shell')).getByText('Running')).toBeInTheDocument();
  });

  it('waiting outranks running when both are true', () => {
    streaming = true;
    renderRail({}, true);
    const current = row('Tauri shell');
    expect(within(current).getByText('Waiting for you')).toBeInTheDocument();
    expect(within(current).queryByText('Running')).toBeNull();
  });

  it('names the project a chat came from when the list spans nested directories', () => {
    dirCtx = { workingDirectory: '/home/me/repo', rootDir: '/home/me/repo' };
    sessionCtx.sessions = [
      session('n1', 'Nested chat', hours(1), '/home/me/repo/packages/battery'),
      session('n2', 'Root chat', hours(2), '/home/me/repo'),
    ];
    renderRail();
    expect(within(row('Nested chat')).getByText(/packages\/battery/)).toBeInTheDocument();
    expect(within(row('Root chat')).getByText(/repo/)).toBeInTheDocument();
  });
});

describe('SessionRail — new chat, projects, settings', () => {
  it('starts a new chat in this window', () => {
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'New chat' }));
    expect(resetToNewSession).toHaveBeenCalledTimes(1);
  });

  it('closes itself after an action when it is a drawer, and stays put when docked', () => {
    const docked = renderRail();
    fireEvent.click(row('Image proxy'));
    expect(docked.hideRail).not.toHaveBeenCalled();
    document.body.innerHTML = '';

    const drawer = renderRail({ narrow: true });
    fireEvent.click(row('Image proxy'));
    expect(drawer.hideRail).toHaveBeenCalledTimes(1);
  });

  it('has nowhere to start a chat until a project is chosen', () => {
    dirCtx = { workingDirectory: null, rootDir: null };
    renderRail();
    expect(screen.getByRole('button', { name: 'New chat' })).toBeDisabled();
    expect(screen.getByText('Choose a project')).toBeInTheDocument();
    expect(screen.queryByTestId('project-switcher')).not.toBeInTheDocument();
  });

  it('hands the project switcher the project\'s alias and a home-shortened path', () => {
    renderRail({
      projects: {
        ...emptyProjects,
        homeDir: '/home/me',
        projects: [{ name: 'ai-bridge', path: '/home/me/ai-bridge', sessionCount: 4, lastModified: hours(1).toISOString(), createdAt: days(9).toISOString() }],
        projectMeta: [{ path: '/home/me/ai-bridge', name: 'Bridge' }],
      },
    });
    expect(screen.getByTestId('project-switcher')).toHaveTextContent('Bridge | ~/ai-bridge');
  });

  it('lists the other projects, most recent first and at most five, as links into a new chat there', () => {
    const entry = (name: string, ageH: number) => ({
      name, path: `/home/me/${name}`, sessionCount: 1, lastModified: hours(ageH).toISOString(), createdAt: days(30).toISOString(),
    });
    renderRail({
      projects: {
        ...emptyProjects,
        projects: [entry('ai-bridge', 1), entry('p1', 9), entry('p2', 3), entry('p3', 20), entry('p4', 6), entry('p5', 30), entry('p6', 40), entry('p7', 50)],
      },
    });
    const section = screen.getByRole('region', { name: 'Other projects' });
    const links = within(section).getAllByRole('link');
    // Each carries a coloured badge with the project's initial, which is decoration (hidden from the name).
    expect(links.map((l) => l.textContent)).toEqual(['Pp2', 'Pp4', 'Pp1', 'Pp3', 'Pp5']);
    expect(links.map((l) => l.getAttribute('title'))).toEqual(['p2', 'p4', 'p1', 'p3', 'p5'].map((name) => `/home/me/${name}`));
    expect(links[0].getAttribute('href')).toContain('/sessions/new');
    expect(decodeURIComponent(links[0].getAttribute('href')!)).toContain('workingDir=/home/me/p2');
  });

  it('calls the list "Projects" when no project is open yet', () => {
    dirCtx = { workingDirectory: null, rootDir: null };
    renderRail({ projects: { ...emptyProjects, projects: [{ name: 'a', path: '/a', sessionCount: 1, lastModified: hours(1).toISOString(), createdAt: hours(1).toISOString() }] } });
    expect(screen.getByRole('region', { name: 'Projects' })).toBeInTheDocument();
  });

  it('opens settings through the same helper every other entry point uses, from the user menu', () => {
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'Menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Settings' }));
    expect(openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_GENERAL);
  });

  it('offers settings and the MCP servers before any project is chosen', () => {
    dirCtx = { workingDirectory: null, rootDir: null };
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'Menu' }));
    expect(screen.getByRole('menuitem', { name: 'Settings' })).toBeEnabled();
    fireEvent.click(screen.getByRole('menuitem', { name: 'MCP servers' }));
    expect(openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_MCP);
  });

  it('names the user in the menu button: the login name the project list carried, else the home folder\'s name', () => {
    renderRail({ projects: { ...emptyProjects, userName: 'ada', homeDir: '/home/lovelace' } });
    expect(screen.getByRole('button', { name: 'ada' })).toHaveAttribute('aria-haspopup', 'menu');
    document.body.innerHTML = '';

    renderRail({ projects: { ...emptyProjects, homeDir: '/home/lovelace' } });
    expect(screen.getByRole('button', { name: 'lovelace' })).toBeInTheDocument();
  });

  it('closes itself after a menu action when it is a drawer', () => {
    const drawer = renderRail({ narrow: true });
    fireEvent.click(screen.getByRole('button', { name: 'Menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Settings' }));
    expect(drawer.hideRail).toHaveBeenCalledTimes(1);
  });
});

describe('SessionRail — /resume', () => {
  it('brings the rail up and puts the keyboard in the chat search', () => {
    const shell = renderRail();
    act(() => { window.dispatchEvent(new CustomEvent(OPEN_SESSION_DROPDOWN_EVENT)); });
    expect(shell.showRail).toHaveBeenCalled();
    expect(screen.getByRole('searchbox')).toHaveFocus();
  });

  it('waits for a collapsed rail to be on screen before moving the keyboard into it', () => {
    const hidden = shellValue({ railVisible: false });
    const tree = (value: AppShellValue) => (
      <MemoryRouter>
        <AppShellContext.Provider value={value}>
          <SessionActivityContext.Provider value={{ waiting: false, setWaiting: vi.fn() }}>
            <SessionRail />
          </SessionActivityContext.Provider>
        </AppShellContext.Provider>
      </MemoryRouter>
    );
    const { rerender } = render(tree(hidden));
    act(() => { window.dispatchEvent(new CustomEvent(OPEN_SESSION_DROPDOWN_EVENT)); });
    expect(hidden.showRail).toHaveBeenCalled();
    expect(document.activeElement).toBe(document.body);

    rerender(tree({ ...hidden, railVisible: true }));
    expect(screen.getByRole('searchbox')).toHaveFocus();
  });
});

describe('SessionRail — hidden', () => {
  it('is out of the tab order and the accessibility tree while collapsed', () => {
    renderRail({ railVisible: false });
    const nav = document.querySelector('nav')!;
    expect(nav).toHaveAttribute('hidden');
    expect(nav.className).toContain('hidden');
    expect(screen.queryByRole('navigation')).not.toBeInTheDocument();
  });
});

describe('SessionRail — search, shortcuts and the foot of the rail (board 2A)', () => {
  it('has a search row that filters the chats by title, with its key written on it', () => {
    renderRail();
    const search = screen.getByRole('searchbox');
    expect(within(search.closest('label')!).getByText(/^(Ctrl\+K|⌘K)$/)).toBeInTheDocument();

    fireEvent.change(search, { target: { value: 'image' } });
    expect(row('Image proxy')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Tauri shell/ })).not.toBeInTheDocument();

    fireEvent.change(search, { target: { value: 'zzzz' } });
    expect(screen.getByText('No chats match.')).toBeInTheDocument();
  });

  it('opens the chat under the cursor on Enter, goes down into the rows with the arrow, and empties on Escape', () => {
    renderRail();
    const search = screen.getByRole('searchbox');
    fireEvent.change(search, { target: { value: 'release' } });
    fireEvent.keyDown(search, { key: 'Enter' });
    expect(switchSession).toHaveBeenCalledWith('s4');

    fireEvent.keyDown(search, { key: 'ArrowDown' });
    expect(row('Release notes')).toHaveFocus();

    search.focus();
    fireEvent.keyDown(search, { key: 'Escape' });
    expect(search).toHaveValue('');
  });

  it('writes the new-chat key on the "New chat" row in the desktop app, where nothing else owns it', () => {
    markers().__TAURI_INTERNALS__ = {};
    _resetRuntimeCache();
    renderRail();
    const newChat = screen.getByRole('button', { name: /^New chat/ });
    expect(within(newChat).getByText(/^(Ctrl\+N|⌘N)$/)).toBeInTheDocument();
  });

  it('starts a new chat on the event the key sends', () => {
    renderRail();
    const detail = { handled: false };
    act(() => { window.dispatchEvent(new CustomEvent('app-shell:new-chat', { detail })); });
    expect(resetToNewSession).toHaveBeenCalledTimes(1);
    // The binding is told the rail took it, so it does not open a window as well.
    expect(detail.handled).toBe(true);
  });

  it('leaves the new-chat event unanswered when there is no project to start a chat in', () => {
    dirCtx = { workingDirectory: null, rootDir: null };
    renderRail();
    const detail = { handled: false };
    act(() => { window.dispatchEvent(new CustomEvent('app-shell:new-chat', { detail })); });
    expect(resetToNewSession).not.toHaveBeenCalled();
    expect(detail.handled).toBe(false);
  });

  it('draws a coloured badge with the project\'s initial on the other projects', () => {
    renderRail({
      projects: {
        ...emptyProjects,
        projects: [
          { name: 'ai-bridge', path: '/home/me/ai-bridge', sessionCount: 1, lastModified: hours(1).toISOString(), createdAt: days(9).toISOString() },
          { name: 'personel-website', path: '/home/me/personel-website', sessionCount: 1, lastModified: hours(2).toISOString(), createdAt: days(9).toISOString() },
        ],
      },
    });
    const link = within(screen.getByRole('region', { name: 'Other projects' })).getByRole('link');
    const badge = link.querySelector('[aria-hidden="true"]') as HTMLElement;
    expect(badge).toHaveTextContent('PW');
    expect(badge.style.backgroundColor).toMatch(/hsl|rgb/);
    // The badge is decoration: the link is still named by the project.
    expect(link).toHaveAccessibleName('personel-website');
  });

  it('has one user menu at the foot instead of a row each (the scheduled-messages and background-task items need their contexts; see RailUserMenu)', () => {
    renderRail();
    expect(screen.queryByRole('button', { name: /MCP servers/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Settings/ })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Menu' }));
    const menu = screen.getByRole('menu', { name: 'Menu' });
    expect(within(menu).getAllByRole('menuitem').map((item) => item.textContent)).toEqual(['Settings', 'MCP servers']);
  });
});

describe('SessionRail — the chats are one Tab stop', () => {
  const tabIndexes = () => Array.from(document.querySelectorAll<HTMLElement>('[data-rail-session]')).map((el) => el.getAttribute('tabindex'));

  it('puts the current chat in the tab order and the others out of it', () => {
    renderRail();
    // s1, s2 (current), s3, s4 in list order.
    expect(tabIndexes()).toEqual(['-1', '0', '-1', '-1']);
  });

  it('moves the one stop with the arrow keys', () => {
    renderRail();
    row('Tauri shell').focus();
    fireEvent.keyDown(row('Tauri shell'), { key: 'ArrowDown' });
    expect(row('Image proxy')).toHaveFocus();
    expect(tabIndexes()).toEqual(['-1', '-1', '0', '-1']);
  });

  it('keeps a row\'s "more actions" button out of the tab order with its row', () => {
    renderRail();
    const more = screen.getAllByRole('button', { name: /^More actions: / });
    expect(more.map((b) => b.getAttribute('tabindex'))).toEqual(['-1', '0', '-1', '-1']);
    // One i18n sentence with the title in it, not a label glued to the title.
    expect(more[1]).toHaveAccessibleName('More actions: Tauri shell');
  });

  it('falls back to the first chat when the current one is not in the list', () => {
    sessionCtx.currentSessionId = null;
    renderRail();
    expect(tabIndexes()).toEqual(['0', '-1', '-1', '-1']);
  });
});

describe('SessionRail — as a drawer', () => {
  it('is a modal dialog when it is a drawer over the conversation, and just the navigation when docked', () => {
    renderRail({ narrow: true });
    const drawer = screen.getByRole('dialog', { name: 'Chats' });
    expect(drawer.tagName).toBe('NAV');
    expect(drawer).toHaveAttribute('aria-modal', 'true');
    document.body.innerHTML = '';

    renderRail();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(screen.getByRole('navigation', { name: 'Chats' })).not.toHaveAttribute('aria-modal');
  });

  it('is not a dialog while a narrow window has it closed', () => {
    renderRail({ narrow: true, railVisible: false });
    expect(document.querySelector('nav')).not.toHaveAttribute('role');
  });
});
