import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, fireEvent, within, act, cleanup } from '@testing-library/react';
import { i18n } from '@/i18n';
import { MemoryRouter } from 'react-router-dom';
import type { ReactNode } from 'react';
import { SessionMetaDto } from '@/dto';
import { Route } from '@/router/routes';
import { MessageType } from '@/shared';
import { OPEN_SESSION_DROPDOWN_EVENT } from '@/commandPalette/sections/context/items';
import { AppShellContext, SessionActivityContext, type AppShellValue } from '../AppShellContext';
import { SETTINGS_SEARCH_INPUT_ID } from '../railState';
import type { ProjectsList } from '@/hooks/useProjectsList';
import { _resetRuntimeCache } from '@/config/environment';

// ---------------------------------------------------------------------------
// What the rail reads: the session context, the stream flag, the working
// directory, the adapter and the settings opener. What is particular to the list
// of environments is in SessionRail.environments.test.tsx.
// ---------------------------------------------------------------------------

// The rail orders chats by calendar day ("Today", "Yesterday") and writes their ages ("3h") against the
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
const navigateToSession = vi.fn();
const resetToNewSession = vi.fn();
const railSearchBridge = vi.hoisted(() => ({ send: vi.fn(), subscribe: vi.fn(() => () => {}), isConnected: true }));
const railSearchSend = railSearchBridge.send;
const mail = vi.hoisted(() => ({ view: null as null | { supported: boolean; waiting: number } }));
vi.mock('@/pages/MailPage/useMail', () => ({ useMail: () => mail }));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContextOrNull: () => railSearchBridge,
  useBridgeContext: () => railSearchBridge,
}));
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings: {}, updateSettingWithScope: vi.fn() }), useSettingsOrNull: () => null }));
const renameSession = vi.fn().mockResolvedValue(undefined);
const deleteSession = vi.fn().mockResolvedValue(undefined);
const openSession = vi.fn().mockResolvedValue(undefined);
const openSettingsAt = vi.fn().mockResolvedValue(undefined);
let sessionCtx: Record<string, unknown>;
let streaming = false;
let dirCtx: { workingDirectory: string | null; rootDir: string | null };

vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => sessionCtx, useSessionContextOrNull: () => sessionCtx }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ isStreaming: streaming }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => dirCtx, useWorkingDir: () => dirCtx }));
vi.mock('@/adapters', () => ({ getAdapter: () => ({ openSession }) }));
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => ({ sessions: {} }) }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: (route: unknown) => openSettingsAt(route) }));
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

/** A chat's row. Its name is its title and the word at its end ("Waiting for you"), so match the start. */
function row(title: string): HTMLElement {
  return screen.getByRole('button', { name: new RegExp(`^${title}`) });
}

function renderRail(over: Partial<AppShellValue> = {}, waiting = false, wrap?: (children: ReactNode) => ReactNode, path = '/') {
  const value = shellValue(over);
  const tree = (
    <MemoryRouter initialEntries={[path]}>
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
  localStorage.removeItem('aibridge:shell:rail-expanded');
  railSearchSend.mockResolvedValue({ results: [], nextCursor: null, scannedFiles: 0, totalFiles: 0, skippedEntries: 0, scopeTruncated: false });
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
    switchSession, navigateToSession, resetToNewSession, renameSession, deleteSession,
    loadMoreSessions: vi.fn(), loadAllSessions: vi.fn(), hasMoreSessions: false,
  };
});

describe('SessionRail — the current project\'s chats', () => {
  it('is a labelled navigation landmark holding the chats of the environment this window is in', () => {
    renderRail();
    const nav = screen.getByRole('navigation', { name: 'Chats' });
    expect(within(nav).getByRole('heading', { name: 'Environments' })).toBeInTheDocument();
    // The chats are one flat list, newest first: no date headings between them.
    expect(within(nav).queryByRole('heading', { name: 'Today' })).not.toBeInTheDocument();
    expect(within(nav).getByRole('button', { name: 'ai-bridge', expanded: true })).toBeInTheDocument();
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
    expect(openSession).toHaveBeenCalledWith('s3', undefined);
    expect(switchSession).not.toHaveBeenCalled();
  });

  it('opens it in a new window on a middle click', () => {
    renderRail();
    fireEvent(row('Image proxy'), new MouseEvent('auxclick', { bubbles: true, cancelable: true, button: 1 }));
    expect(openSession).toHaveBeenCalledWith('s3', undefined);
  });

  it('offers a new window, rename and delete in the row menu, from the keyboard-reachable button', () => {
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Image proxy' }));
    const menu = screen.getByRole('menu', { name: 'Image proxy' });
    expect(within(menu).getAllByRole('menuitem').map((i) => i.textContent)).toEqual([
      'Open in new window', 'Pin chat', 'Archive', 'Copy title', 'Rename chat', 'Delete chat',
    ]);

    fireEvent.click(within(menu).getByRole('menuitem', { name: 'Open in new window' }));
    expect(openSession).toHaveBeenCalledWith('s3', undefined);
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
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename chat' }));
    const input = screen.getByRole('textbox', { name: 'Rename chat' });
    fireEvent.change(input, { target: { value: 'Image proxy, gateway test' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(renameSession).toHaveBeenCalledWith('s3', 'Image proxy, gateway test');

    renameSession.mockClear();
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Release notes' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename chat' }));
    const second = screen.getByRole('textbox', { name: 'Rename chat' });
    fireEvent.change(second, { target: { value: 'nope' } });
    fireEvent.keyDown(second, { key: 'Escape' });
    expect(renameSession).not.toHaveBeenCalled();
  });

  it('deletes through the dropdown\'s confirmation', async () => {
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'More actions: Image proxy' }));
    await act(async () => {
      fireEvent.click(screen.getByRole('menuitem', { name: 'Delete chat' }));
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
    expect(screen.getByRole('button', { name: 'ai-bridge', expanded: true })).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowDown' });
    expect(first).toHaveFocus();
  });

  it('opens the chat above or below the open one on the previous and next chat keys', () => {
    renderRail();
    fireEvent.keyDown(window, { key: 'PageDown', ctrlKey: true });
    // A plain click, though Ctrl is held: the key moves this window, it opens no other.
    expect(switchSession).toHaveBeenLastCalledWith('s3');
    expect(openSession).not.toHaveBeenCalled();
    fireEvent.keyDown(window, { key: 'PageUp', ctrlKey: true });
    expect(switchSession).toHaveBeenLastCalledWith('s1');
  });

  it('stays at the ends of the rail and leaves the terminal panel its keys', () => {
    sessionCtx = { ...sessionCtx, currentSessionId: 's1' };
    renderRail();
    fireEvent.keyDown(window, { key: 'PageUp', ctrlKey: true });
    expect(switchSession).not.toHaveBeenCalled();
    const shell = document.createElement('div');
    shell.setAttribute('data-terminal-panel', '');
    document.body.appendChild(shell);
    fireEvent.keyDown(shell, { key: 'PageDown', ctrlKey: true });
    expect(switchSession).not.toHaveBeenCalled();
    shell.remove();
  });

  it('says it is loading before it says there are no chats', () => {
    sessionCtx.sessions = [];
    sessionCtx.isLoading = true;
    renderRail();
    expect(screen.getByText('Loading chats…')).toBeInTheDocument();
    expect(screen.queryByText('No chats yet')).not.toBeInTheDocument();
  });

  it('says so when the project has no chats', () => {
    sessionCtx.sessions = [];
    renderRail();
    expect(screen.getByText('No chats yet')).toBeInTheDocument();
  });

  it('does not call a list that could not be loaded empty', () => {
    sessionCtx.sessions = [];
    sessionCtx.sessionsFailed = true;
    renderRail();
    expect(screen.getByText('The chats could not be loaded.')).toBeInTheDocument();
    expect(screen.queryByText('No chats yet')).not.toBeInTheDocument();
  });


  it('shows the first chats, and the next ones and the next page on "Show more"', () => {
    const loadMoreSessions = vi.fn();
    sessionCtx.sessions = Array.from({ length: 10 }, (_, index) => session(`m${index}`, `Chat ${index}`, hours(index + 1)));
    sessionCtx.currentSessionId = 'm9';
    sessionCtx.hasMoreSessions = true;
    sessionCtx.loadMoreSessions = loadMoreSessions;
    renderRail();
    // Eight, and the open one wherever it sits.
    expect(document.querySelectorAll('[data-rail-session]')).toHaveLength(9);
    expect(row('Chat 9')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Chat 8/ })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Show more' }));
    expect(document.querySelectorAll('[data-rail-session]')).toHaveLength(10);
    expect(loadMoreSessions).toHaveBeenCalledTimes(1);
  });
});

describe('SessionRail — what each chat is doing', () => {
  it('keeps each chat to one line and has when it was touched in its tooltip', () => {
    renderRail();
    expect(row('Release notes').getAttribute('title')).toBe('Release notes\n20d');
    expect(row('Release notes')).not.toHaveTextContent('20d');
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

describe('SessionRail — new chat, settings', () => {
  it('hides the chat side of the rail with one wrapper in settings mode, keeping it mounted', () => {
    // The chat parts must disappear for real: a Tailwind display class on an
    // element would beat the `hidden` attribute, so the whole block is one
    // element whose own class is `hidden` (never `hidden` beside `flex`/`contents`).
    renderRail({}, false, undefined, '/settings/model');

    const chat = screen.getByTestId('rail-chat');
    expect(chat).toHaveClass('hidden');
    expect(chat).not.toHaveClass('contents');
    expect(chat).not.toHaveClass('flex');
    // Everything chat-specific is inside it, and still mounted (the list, its
    // scroll position and a streaming chat survive a visit to settings).
    expect(within(chat).getByRole('searchbox')).toBeInTheDocument();
    expect(within(chat).getByText('New chat')).toBeInTheDocument();
    expect(chat.querySelector('[data-rail-session]')).toBeInTheDocument();

    // The settings navigation is what shows instead, and the user menu stays.
    expect(document.getElementById('app-shell-settings-nav')).toBeInTheDocument();
    expect(screen.getByRole('navigation', { name: 'Settings' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Menu' })).toBeVisible();
  });

  it('shows the chat side again as direct rail content outside settings', () => {
    renderRail();
    const chat = screen.getByTestId('rail-chat');
    expect(chat).toHaveClass('contents');
    expect(chat).not.toHaveClass('hidden');
    expect(chat).not.toHaveClass('flex');
  });

  it('puts the keyboard in the settings search on Ctrl+K while settings use the rail', () => {
    // The chat search is hidden then; the same key must not land in it.
    const settingsSearch = document.createElement('input');
    settingsSearch.id = SETTINGS_SEARCH_INPUT_ID;
    document.body.appendChild(settingsSearch);
    try {
      renderRail({}, false, undefined, '/settings/model');
      act(() => { window.dispatchEvent(new CustomEvent(OPEN_SESSION_DROPDOWN_EVENT)); });
      expect(settingsSearch).toHaveFocus();
      const chatSearch = document.querySelector<HTMLInputElement>('[data-testid="rail-chat"] input[type="text"]');
      expect(chatSearch).not.toHaveFocus();
    } finally {
      settingsSearch.remove();
    }
  });

  it('starts a new chat in this window', () => {
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'New chat' }));
    expect(resetToNewSession).toHaveBeenCalledTimes(1);
  });

  it('marks "New chat" current only on the new-chat route, not on the project selector', () => {
    // No session is open in either case, so the URL is what tells the row apart.
    sessionCtx.currentSessionId = null;
    renderRail();
    expect(screen.getByRole('button', { name: 'New chat' })).not.toHaveAttribute('aria-current');
    document.body.innerHTML = '';

    renderRail({}, false, undefined, '/sessions/new');
    expect(screen.getByRole('button', { name: 'New chat' })).toHaveAttribute('aria-current', 'page');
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

  it('offers both a new chat and a folder before a project is chosen', () => {
    dirCtx = { workingDirectory: null, rootDir: null };
    renderRail();
    expect(screen.getByRole('button', { name: 'New chat' })).toBeEnabled();
    expect(screen.getByText('Open a folder to start working in it.')).toBeInTheDocument();
  });

  it('opens settings through the same helper every other entry point uses, from the user menu', () => {
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'Menu' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Settings' }));
    expect(openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_MODEL);
  });

  it('offers settings and the guide before any project is chosen', () => {
    dirCtx = { workingDirectory: null, rootDir: null };
    renderRail();
    fireEvent.click(screen.getByRole('button', { name: 'Menu' }));
    expect(screen.getByRole('menuitem', { name: 'Guide' })).toBeEnabled();
    fireEvent.click(screen.getByRole('menuitem', { name: 'Settings' }));
    expect(openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_MODEL);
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
    fireEvent.click(screen.getByRole('menuitem', { name: 'Guide' }));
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
  it('has a search row that filters the chats by title, with its key written on it', async () => {
    renderRail();
    const search = screen.getByRole('searchbox');
    expect(within(search.closest('label')!).getByText(/^(Ctrl\+Shift\+K|⌘⇧K)$/)).toBeInTheDocument();

    fireEvent.change(search, { target: { value: 'image' } });
    expect(row('Image proxy')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Tauri shell/ })).not.toBeInTheDocument();

    fireEvent.change(search, { target: { value: 'zzzz' } });
    // The title filter is instant; the empty line waits for the content search to finish empty, and
    // says where was searched.
    expect(await screen.findByText('No chats match in ai-bridge.')).toBeInTheDocument();
    // Nowhere else to look.
    expect(screen.queryByRole('button', { name: 'Search all projects' })).not.toBeInTheDocument();
  });

  it('lists matches inside chats under "In chats" and opens one, without repeating a title match', async () => {
    railSearchSend.mockResolvedValue({
      results: [
        { workingDir: '/home/me/ai-bridge', sessionId: 's4', messageUuid: 'm4', sourceMessageUuid: 'm4', title: 'Release notes', role: 'assistant', snippet: 'the assistant wrote this word' },
        { workingDir: '/home/me/ai-bridge', sessionId: 's2', messageUuid: 'm2', sourceMessageUuid: 'm2', title: 'Tauri shell', role: 'user', snippet: 'release inside the chat' },
        { workingDir: '/home/me/ai-bridge', sessionId: 'task-1', messageUuid: 'm9', sourceMessageUuid: 'm9', title: 'A task', role: 'user', snippet: 'release in a task' },
      ],
      nextCursor: null, scannedFiles: 2, totalFiles: 2, skippedEntries: 0, scopeTruncated: false,
    });
    renderRail();
    const search = screen.getByRole('searchbox');
    fireEvent.change(search, { target: { value: 'release' } });

    expect(await screen.findByRole('heading', { name: 'In chats' })).toBeInTheDocument();
    // s4 matched by title, so it is not repeated in "In chats"; s2 did not.
    expect(await screen.findByText('release inside the chat')).toBeInTheDocument();
    expect(screen.queryByText('the assistant wrote this word')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /Tauri shell.*release inside the chat/ }));
    // At the message that says it.
    expect(navigateToSession).toHaveBeenLastCalledWith('s2', '/home/me/ai-bridge', { messageUuid: 'm2' });
    // The chat of a delegated task has no row of its own on the list.
    fireEvent.click(screen.getByRole('button', { name: /A task.*release in a task/ }));
    expect(navigateToSession).toHaveBeenLastCalledWith('task-1', '/home/me/ai-bridge', { messageUuid: 'm9' });
    expect(railSearchSend).toHaveBeenCalledWith(
      MessageType.SEARCH_CONVERSATIONS,
      expect.objectContaining({ query: 'release', workingDir: '/home/me/ai-bridge', allProjects: false }),
    );
  });

  it('cancels the previous content search on the next keystroke', async () => {
    // A search that never answers, so the first one is still running when the query changes.
    railSearchSend.mockReturnValue(new Promise(() => {}));
    renderRail();
    const search = screen.getByRole('searchbox');
    fireEvent.change(search, { target: { value: 'alpha' } });
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 300)); });
    const first = railSearchSend.mock.calls.find(([type]) => type === MessageType.SEARCH_CONVERSATIONS)?.[1] as { searchId?: string };
    expect(first?.searchId).toEqual(expect.any(String));

    fireEvent.change(search, { target: { value: 'alphabet' } });
    expect(railSearchSend).toHaveBeenCalledWith(
      MessageType.CANCEL_CONVERSATION_SEARCH,
      expect.objectContaining({ searchId: first?.searchId }),
    );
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
    const newChat = screen.getByRole('button', { name: 'New chat' });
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

  it('opens a folderless chat on the new-chat shortcut with no project', () => {
    dirCtx = { workingDirectory: null, rootDir: null };
    renderRail();
    const detail = { handled: false };
    act(() => { window.dispatchEvent(new CustomEvent('app-shell:new-chat', { detail })); });
    expect(resetToNewSession).not.toHaveBeenCalled();
    expect(detail.handled).toBe(true);
    expect(railSearchSend).toHaveBeenCalledWith(MessageType.OPEN_CHAT_WITHOUT_FOLDER, {});
  });

  it('has one user menu at the foot instead of a row each (the rows of a chat need their contexts; see RailUserMenu)', () => {
    renderRail();
    expect(screen.queryByRole('button', { name: /Guide/ })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Settings' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Menu' }));
    const menu = screen.getByRole('menu', { name: 'Menu' });
    expect(within(menu).getAllByRole('menuitem').map((item) => item.textContent)).toEqual(['Settings', 'Guide']);
  });

  it('has a row each under New chat for the scheduled tasks, the board and the agents and skills, which open their page', () => {
    renderRail({}, false, undefined, '/sessions/new');
    const pages = Array.from(document.querySelectorAll<HTMLElement>('[data-rail-page]'));
    expect(pages.map((page) => page.textContent)).toEqual(['Scheduled tasks', 'Jira & PRs', 'Subagents & skills', 'Office']);
    expect(pages.every((page) => !page.hasAttribute('aria-current'))).toBe(true);

    fireEvent.click(screen.getByRole('button', { name: 'Jira & PRs' }));
    expect(screen.getByRole('button', { name: 'Jira & PRs' })).toHaveAttribute('aria-current', 'page');

    fireEvent.click(screen.getByRole('button', { name: 'Subagents & skills' }));
    expect(screen.getByRole('button', { name: 'Subagents & skills' })).toHaveAttribute('aria-current', 'page');
    expect(screen.getByRole('button', { name: 'Jira & PRs' })).not.toHaveAttribute('aria-current');
  });

  it('has a row for the mail where Outlook can be read, with how many mails wait for an answer', async () => {
    await i18n.loadNamespaces('mail');
    mail.view = { supported: true, waiting: 2 };
    try {
      renderRail({}, false, undefined, '/sessions/new');
      const page = document.querySelector<HTMLElement>('[data-rail-page="mail"]')!;
      expect(page.querySelector('.sr-only')).toHaveTextContent('2 mails wait for your answer');
      fireEvent.click(page);
      expect(page).toHaveAttribute('aria-current', 'page');
      cleanup();
      mail.view = { supported: false, waiting: 0 };
      renderRail({}, false, undefined, '/sessions/new');
      expect(document.querySelector('[data-rail-page="mail"]')).toBeNull();
    } finally {
      mail.view = null;
    }
  });

  it.each(['/agents', '/skills', '/teams', '/teams/t1'])('keeps the Subagents & skills row current at %s', (path) => {
    renderRail({}, false, undefined, path);
    expect(screen.getByRole('button', { name: 'Subagents & skills' })).toHaveAttribute('aria-current', 'page');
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
    // The environment's own button comes first and, while a chat is the stop, is out of it too.
    const more = screen.getAllByRole('button', { name: /^More actions: / });
    expect(more.map((b) => b.getAttribute('tabindex'))).toEqual(['-1', '-1', '0', '-1', '-1']);
    // One i18n sentence with the title in it, not a label glued to the title.
    expect(more[2]).toHaveAccessibleName('More actions: Tauri shell');
  });

  it('falls back to the environment\'s heading when the current chat is not in the list', () => {
    sessionCtx.currentSessionId = null;
    renderRail();
    expect(tabIndexes()).toEqual(['-1', '-1', '-1', '-1']);
    expect(screen.getByRole('button', { name: 'ai-bridge', expanded: true })).toHaveAttribute('tabindex', '0');
  });
});

describe('SessionRail — width', () => {
  it('starts at 288px and moves with the keyboard between 240 and 400px', () => {
    localStorage.removeItem('aibridge:shell:rail-width');
    renderRail();
    const rail = screen.getByRole('navigation', { name: 'Chats' });
    expect(rail).toHaveStyle({ width: '288px' });
    const handle = screen.getByRole('separator', { name: 'Resize the chat list' });
    expect(handle).toHaveAttribute('aria-valuenow', '288');

    fireEvent.keyDown(handle, { key: 'ArrowRight' });
    expect(rail).toHaveStyle({ width: '296px' });
    expect(handle).toHaveAttribute('aria-valuenow', '296');
    fireEvent.keyDown(handle, { key: 'End' });
    expect(rail).toHaveStyle({ width: '400px' });
    fireEvent.keyDown(handle, { key: 'ArrowRight' });
    expect(rail).toHaveStyle({ width: '400px' });
    fireEvent.keyDown(handle, { key: 'Home' });
    expect(rail).toHaveStyle({ width: '240px' });
    fireEvent.keyDown(handle, { key: 'ArrowLeft' });
    expect(rail).toHaveStyle({ width: '240px' });

    fireEvent.doubleClick(handle);
    expect(rail).toHaveStyle({ width: '288px' });
    expect(localStorage.getItem('aibridge:shell:rail-width')).toBe('288');
    localStorage.removeItem('aibridge:shell:rail-width');
  });

  it('marks the current chat row with the pressed surface and caps the drawer to the screen', () => {
    renderRail();
    expect(row('Tauri shell').className).toContain('bg-surface-pressed');
    expect(row('Image proxy').className).not.toContain('bg-surface-pressed');
    expect(row('Tauri shell')).toHaveAttribute('aria-current', 'page');
    expect(row('Image proxy')).not.toHaveAttribute('aria-current');
    cleanup();

    renderRail({ narrow: true });
    expect(screen.getByRole('dialog', { name: 'Chats' }).className).toContain('max-w-[calc(100vw-48px)]');
  });

  it('has no resize edge in the narrow drawer, where the rail fills the window', () => {
    renderRail({ narrow: true });
    expect(screen.queryByRole('separator', { name: 'Resize the chat list' })).toBeNull();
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
