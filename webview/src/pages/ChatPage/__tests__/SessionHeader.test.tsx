import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within, act } from '@testing-library/react';
import { OPEN_SESSION_DROPDOWN_EVENT } from '@/commandPalette/sections/context/items';
import userEvent from '@testing-library/user-event';
import { useState, type ReactNode } from 'react';
import { QueryClientProvider } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { SessionHeader } from '../SessionHeader/index';
import { ChatHarnessContext } from '@/hooks/useChatHarness';
import { SessionMetaDto } from '../../../dto';
import type { SessionState } from '../../../types';
import { Route } from '@/router';
import { setCurrentSettings } from '@/utils/openSettingsAt';
import { DEFAULT_SETTINGS, type SettingsState } from '@/types/settings';

// Helpers that build dates relative to the test run.
// The reference time is pinned to "today at noon". Running just after midnight
// (e.g. 00:00-02:00) would push hoursAgo(2) into yesterday and drop the "Today"
// group; pinning prevents that time-dependent flakiness.
const now = (() => {
  const d = new Date();
  d.setHours(12, 0, 0, 0);
  return d;
})();
const daysAgo = (days: number) => new Date(now.getTime() - days * 24 * 60 * 60 * 1000);
const hoursAgo = (hours: number) => new Date(now.getTime() - hours * 60 * 60 * 1000);

const mockSessions: SessionMetaDto[] = [
  { id: 'session-1', title: 'First Chat', updatedAt: hoursAgo(2), createdAt: hoursAgo(3), messageCount: 3, isSidechain: false },           // Today
  { id: 'session-2', title: 'Second Chat', updatedAt: daysAgo(1), createdAt: daysAgo(1), messageCount: 2, isSidechain: false },            // Yesterday
  { id: 'session-3', title: 'API Discussion', updatedAt: daysAgo(5), createdAt: daysAgo(5), messageCount: 5, isSidechain: false },         // Past week
];

// Mock context values
const mockSwitchSession = vi.fn();
const mockLoadSessions = vi.fn();
const mockSend = vi.fn();

// The parts of each context SessionHeader reads; tests reassign fields per case.
let mockSessionCtxValue: Record<string, unknown>;
let mockSettingsValue: { settings: Record<string, unknown>; updateSettingWithScope: ReturnType<typeof vi.fn> };

// Mock SessionContext
vi.mock('../../../contexts/SessionContext', () => ({
  useSessionContext: () => mockSessionCtxValue,
}));

// Mock SettingsContext (other header widgets read it)
vi.mock('../../../contexts/SettingsContext', () => ({
  useSettings: () => mockSettingsValue,
}));

// SettingsButton goes through openSettingsAt(), which asks the adapter for a
// dedicated tab when the stored preference says new-tab.
const mockOpenSettingsAdapter = vi.fn();
vi.mock('@/adapters', () => ({
  getAdapter: () => ({ openSettings: mockOpenSettingsAdapter }),
}));

// Mock BridgeContext
vi.mock('../../../contexts/BridgeContext', () => ({
  useBridgeContext: () => ({
    send: mockSend,
    subscribe: vi.fn(() => vi.fn()),
    isConnected: true,
  }),
}));

// Mock react-router-dom (ProjectButton uses useNavigate, SettingsButton uses useRouter)
vi.mock('react-router-dom', () => ({
  useNavigate: () => vi.fn(),
  useLocation: () => ({ pathname: '/' }),
  useParams: () => ({}),
}));

// Mock WorkingDirContext (ProjectButton uses useWorkingDir)
vi.mock('../../../contexts/WorkingDirContext', () => {
  const value = {
    workingDirectory: '/test',
    setWorkingDirectory: vi.fn(),
    rootDir: '/test',
  };
  // SessionList reads the anchor through the tolerant hook to decide whether a
  // row needs an origin badge, so the mock has to expose both entry points.
  return { useWorkingDir: () => value, useWorkingDirOrNull: () => value };
});

// Mock AuthContext (AccountSwitcher uses useAuthContext). Logged-out → the
// account switcher renders nothing, leaving these header tests unaffected.
vi.mock('../../../contexts/AuthContext', () => ({
  useAuthContext: () => ({ loggedIn: false, refetch: vi.fn() }),
}));

// Mock WorkflowStateContext (BackgroundTasksButton uses useWorkflowState)
vi.mock('../../../contexts/WorkflowStateContext', () => ({
  useWorkflowState: () => ({
    tasks: [],
    getByToolUseId: () => undefined,
    runningTasks: [],
    finishedTasks: [],
    clearFinished: vi.fn(),
    panelOpen: false,
    openPanel: vi.fn(),
    closePanel: vi.fn(),
    focusedToolUseId: null,
  }),
}));

// Mock ScheduledMessagesContext (ScheduledMessagesButton uses useScheduledMessages)
vi.mock('../../../contexts/ScheduledMessagesContext', () => ({
  useScheduledMessages: () => ({
    reservations: [],
    cancel: vi.fn(),
    panelOpen: false,
    openPanel: vi.fn(),
    closePanel: vi.fn(),
    editing: null,
    startEdit: vi.fn(),
    stopEdit: vi.fn(),
  }),
}));

// Mock ChatStreamContext (TokenBatteryButton → useUsageData → useChatStreamContext)
vi.mock('../../../contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({
    messages: [],
    isStreaming: false,
    error: null,
    streamingMessageId: null,
    input: '',
    setInput: vi.fn(),
    handleSubmit: vi.fn(),
    sendMessage: vi.fn(),
    stop: vi.fn(),
    continue: vi.fn(),
  }),
}));

// TokenBatteryButton → useUsageData → useUsageQuery needs a QueryClient.
function QueryWrapper({ children }: { children: ReactNode }) {
  const [client] = useState(() => createTestQueryClient());
  return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}

beforeEach(() => {
  mockSwitchSession.mockReset();
  mockLoadSessions.mockReset();
  mockSend.mockReset();

  mockSessionCtxValue = {
    sessions: mockSessions,
    currentSessionId: 'session-1',
    currentSession: mockSessions[0],
    isLoading: false,
    sessionState: 'idle' as SessionState,
    workingDirectory: '/test',
    switchSession: mockSwitchSession,
    loadSessions: mockLoadSessions,
    resetToNewSession: vi.fn(),
    openNewTab: vi.fn(),
    openSettings: vi.fn(),
    deleteSession: vi.fn(),
    renameSession: vi.fn(),
    setSessionState: vi.fn(),
    setWorkingDirectory: vi.fn(),
  };

  mockSettingsValue = {
    settings: { openSettingsAs: 'overlay' },
    updateSettingWithScope: vi.fn(),
  };

  // openSettingsAt reads the open-mode preference from this module-scope mirror
  // (kept in sync by SettingsContext in real usage; mocked away here, so we seed
  // it directly) — reset it so one test's stored preference cannot leak into
  // the next.
  mockOpenSettingsAdapter.mockReset();
  setCurrentSettings({ ...DEFAULT_SETTINGS } as SettingsState);
});

describe('SessionHeader', () => {
  it('names the harness the chat runs on in the top-left, Claude by default', () => {
    const { container, unmount } = render(<SessionHeader />, { wrapper: QueryWrapper });
    expect(container.querySelector('.workbench-session-name')).toHaveTextContent(/^Claude$/);
    unmount();

    const { container: deepseek } = render(
      <ChatHarnessContext.Provider value="deepseek"><SessionHeader /></ChatHarnessContext.Provider>,
      { wrapper: QueryWrapper },
    );
    expect(deepseek.querySelector('.workbench-session-name')).toHaveTextContent('DeepSeek Harness');
  });

  it('opens/closes the dropdown when the dropdown toggle button is clicked', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Initial state: dropdown closed
    expect(screen.queryByPlaceholderText('Search sessions...')).not.toBeInTheDocument();

    // Click the toggle button → dropdown opens
    const toggleButton = screen.getByRole('button', { name: /Past Conversations/i });
    await user.click(toggleButton);
    expect(screen.getByPlaceholderText('Search sessions...')).toBeInTheDocument();

    // Click again → dropdown closes
    await user.click(toggleButton);
    expect(screen.queryByPlaceholderText('Search sessions...')).not.toBeInTheDocument();
  });

  it('opens the dropdown and focuses the search box when the /resume event (open-session-dropdown) is dispatched', async () => {
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Initial state: dropdown closed
    expect(screen.queryByPlaceholderText('Search sessions...')).not.toBeInTheDocument();

    // The event the `/resume` slash command dispatches
    act(() => {
      window.dispatchEvent(new CustomEvent(OPEN_SESSION_DROPDOWN_EVENT));
    });

    const searchInput = screen.getByPlaceholderText('Search sessions...');
    expect(searchInput).toBeInTheDocument();
    expect(searchInput).toHaveFocus();
  });

  it('moves between sessions with ArrowDown and enters one with Enter', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));
    const searchInput = screen.getByPlaceholderText('Search sessions...');

    // -1 → 0(First Chat) → 1(Second Chat)
    fireEvent.keyDown(searchInput, { key: 'ArrowDown' });
    fireEvent.keyDown(searchInput, { key: 'ArrowDown' });
    fireEvent.keyDown(searchInput, { key: 'Enter' });

    expect(mockSwitchSession).toHaveBeenCalledWith('session-2');
  });

  it('does not enter any session on Enter when no session is highlighted', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));
    const searchInput = screen.getByPlaceholderText('Search sessions...');

    // No arrow key pressed yet (highlightedIndex = -1)
    fireEvent.keyDown(searchInput, { key: 'Enter' });

    expect(mockSwitchSession).not.toHaveBeenCalled();
  });

  it('closes the dropdown on Escape', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));
    const searchInput = screen.getByPlaceholderText('Search sessions...');
    expect(searchInput).toBeInTheDocument();

    fireEvent.keyDown(searchInput, { key: 'Escape' });

    expect(screen.queryByPlaceholderText('Search sessions...')).not.toBeInTheDocument();
  });

  it('reloads the session list on Cmd/Ctrl+Shift+P while the dropdown is open', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    mockLoadSessions.mockClear();
    fireEvent.keyDown(window, { key: 'P', ctrlKey: true, shiftKey: true });

    expect(mockLoadSessions).toHaveBeenCalledTimes(1);
  });

  it('shows the matching session when searching by session id (uuid)', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    const searchInput = screen.getByPlaceholderText('Search sessions...');
    await user.type(searchInput, 'session-3');

    const dropdown = document.querySelector('.max-h-80');
    expect(within(dropdown as HTMLElement).getByText('API Discussion')).toBeInTheDocument();
    expect(within(dropdown as HTMLElement).queryByText('First Chat')).not.toBeInTheDocument();
    expect(within(dropdown as HTMLElement).queryByText('Second Chat')).not.toBeInTheDocument();
  });

  it('closes the dropdown on a click outside it', async () => {
    const user = userEvent.setup();
    const { container } = render(<SessionHeader />, { wrapper: QueryWrapper });

    // Open the dropdown
    const toggleButton = screen.getByRole('button', { name: /Past Conversations/i });
    await user.click(toggleButton);
    expect(screen.getByPlaceholderText('Search sessions...')).toBeInTheDocument();

    // Click outside
    fireEvent.mouseDown(container);
    expect(screen.queryByPlaceholderText('Search sessions...')).not.toBeInTheDocument();
  });

  it('renders the session list correctly', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Open the dropdown
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Check the full session list inside the dropdown
    const dropdown = document.querySelector('.max-h-80');
    expect(within(dropdown as HTMLElement).getByText('First Chat')).toBeInTheDocument();
    expect(within(dropdown as HTMLElement).getByText('Second Chat')).toBeInTheDocument();
    expect(within(dropdown as HTMLElement).getByText('API Discussion')).toBeInTheDocument();
  });

  it('shows a filtered session list when a search query is typed', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Open the dropdown
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Type a search query
    const searchInput = screen.getByPlaceholderText('Search sessions...');
    await user.type(searchInput, 'API');

    // Check the filtered results inside the dropdown
    const dropdown = document.querySelector('.max-h-80');
    expect(within(dropdown as HTMLElement).getByText('API Discussion')).toBeInTheDocument();
    expect(within(dropdown as HTMLElement).queryByText('First Chat')).not.toBeInTheDocument();
    expect(within(dropdown as HTMLElement).queryByText('Second Chat')).not.toBeInTheDocument();
  });

  it('shows the "No matching sessions" message when nothing matches the query', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Open the dropdown
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Type a query that matches nothing
    const searchInput = screen.getByPlaceholderText('Search sessions...');
    await user.type(searchInput, 'nonexistent');

    // Check the message
    expect(screen.getByText('No matching sessions')).toBeInTheDocument();
  });

  it('shows the "No sessions yet" message when the session list is empty', async () => {
    const user = userEvent.setup();
    mockSessionCtxValue.sessions = [];
    mockSessionCtxValue.currentSession = null;
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Open the dropdown (with no sessions the title is Past Conversations)
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Check the message
    expect(screen.getByText('No sessions yet')).toBeInTheDocument();
  });

  it('calls switchSession and closes the dropdown when a session is clicked', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Open the dropdown
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Find the session button inside the dropdown menu
    const dropdown = document.querySelector('.max-h-80');
    const sessionButtons = within(dropdown as HTMLElement).getAllByRole('button');
    const secondChatButton = sessionButtons.find(
      button => button.textContent?.includes('Second Chat')
    );
    await user.click(secondChatButton!);

    // Check that switchSession was called
    expect(mockSwitchSession).toHaveBeenCalledWith('session-2');

    // Check that the dropdown closed
    expect(screen.queryByPlaceholderText('Search sessions...')).not.toBeInTheDocument();
  });


  it('opens new chat directly and keeps the menu free of duplicate new-tab actions', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });
    await user.click(screen.getByRole('button', { name: 'Open New Tab' }));
    expect(mockSessionCtxValue.openNewTab).toHaveBeenCalledTimes(1);
    await user.click(screen.getByTitle('More'));
    expect(within(screen.getByRole('dialog', { name: 'More' })).queryByText('Open New Tab')).not.toBeInTheDocument();
  });
  it('keeps one plus with a previously pinned dock layout', () => {
    mockSettingsValue.settings.dockLayout = { order: ['newTab'], visible: ['newTab'] };
    render(<SessionHeader />, { wrapper: QueryWrapper });
    expect(screen.getAllByRole('button', { name: 'Open New Tab' })).toHaveLength(1);
  });
  it('opens settings using the saved new-tab preference', async () => {
    const user = userEvent.setup();
    setCurrentSettings({ ...DEFAULT_SETTINGS, openSettingsAs: 'new-tab' } as SettingsState);
    render(<SessionHeader />, { wrapper: QueryWrapper });
    await user.click(screen.getByTitle('More'));
    await user.click(within(screen.getByRole('dialog', { name: 'More' })).getByRole('button', { name: 'Settings' }));
    expect(mockOpenSettingsAdapter).toHaveBeenCalledWith(Route.SETTINGS_GENERAL);
  });
  it('opens overlay settings without creating a new tab', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });
    await user.click(screen.getByTitle('More'));
    await user.click(within(screen.getByRole('dialog', { name: 'More' })).getByRole('button', { name: 'Settings' }));
    expect(mockOpenSettingsAdapter).not.toHaveBeenCalled();
  });
  it('lists the five header items with a handle and an eye each, and no account or tunnel', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });
    await user.click(screen.getByTitle('More'));
    const menu = screen.getByRole('dialog', { name: 'More' });
    expect(menu.querySelectorAll('[data-dock-item]')).toHaveLength(5);
    expect(within(menu).getAllByTitle('Drag to rearrange')).toHaveLength(5);
    expect(within(menu).getAllByRole('button', { name: 'Add to dock' })).toHaveLength(5);
    expect(screen.queryByText('Switch account')).not.toBeInTheDocument();
  });
  it('shows a docked item beside ⋮', () => {
    mockSettingsValue.settings.dockLayout = { order: [], visible: ['settings', 'mcpServers'] };
    render(<SessionHeader />, { wrapper: QueryWrapper });
    expect(screen.getByRole('button', { name: 'Settings' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'MCP Servers' })).toBeInTheDocument();
  });
  it('supports keyboard traversal and restores focus on Escape without saving layout', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });
    await user.click(screen.getByTitle('More'));
    const items = Array.from(screen.getByRole('dialog', { name: 'More' }).querySelectorAll('[data-dock-run]'));
    expect(items[0]).toHaveFocus();
    await user.keyboard('{ArrowDown}');
    expect(items[1]).toHaveFocus();
    await user.keyboard('{End}');
    expect(items[4]).toHaveFocus();
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(screen.getByTitle('More')).toHaveFocus();
    expect(mockSettingsValue.updateSettingWithScope).not.toHaveBeenCalled();
  });

  it('shows the current session with the highlight style', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Open the dropdown
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Check the current session
    const sessionButtons = screen.getAllByRole('button');
    const currentSessionButton = sessionButtons.find(
      button => button.textContent?.includes('First Chat') && button.classList.contains('bg-[var(--surface-selected)]')
    );

    expect(currentSessionButton).toBeInTheDocument();
    expect(currentSessionButton).toHaveClass('text-text-primary', 'bg-[var(--surface-selected)]');
  });

  it('shows inactive sessions with a different style', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Open the dropdown
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Check an inactive session
    const sessionButtons = screen.getAllByRole('button');
    const inactiveSessionButton = sessionButtons.find(
      button => button.textContent?.includes('Second Chat')
    );

    expect(inactiveSessionButton).toHaveClass('text-text-secondary');
    expect(inactiveSessionButton).not.toHaveClass('bg-[var(--surface-selected)]');
  });

  it('shows "Past Conversations" when there is no session title', () => {
    mockSessionCtxValue.currentSession = null;
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Check that "Past Conversations" is shown
    expect(screen.getByText('Past Conversations')).toBeInTheDocument();
  });

  it('shows a relative time when the session has updatedAt', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Open the dropdown
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Find the session button inside the dropdown
    const dropdown = document.querySelector('.max-h-80');
    const sessionButtons = within(dropdown as HTMLElement).getAllByRole('button');
    const firstChatButton = sessionButtons.find(
      button => button.textContent?.includes('First Chat')
    );

    // Check that a relative time is shown (the exact value depends on getRelativeTime)
    expect(firstChatButton?.textContent).toMatch(/\d+[mhd]|now/);
  });

  it('handles a regex search correctly', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Open the dropdown
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Type a regex query
    const searchInput = screen.getByPlaceholderText('Search sessions...');
    await user.type(searchInput, '^API');

    // Check the filtered results inside the dropdown
    const dropdown = document.querySelector('.max-h-80');
    expect(within(dropdown as HTMLElement).getByText('API Discussion')).toBeInTheDocument();
    expect(within(dropdown as HTMLElement).queryByText('First Chat')).not.toBeInTheDocument();
  });

  it('falls back to an includes search for an invalid regex query', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Open the dropdown
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Type an invalid regex query (fireEvent avoids special-character issues)
    const searchInput = screen.getByPlaceholderText('Search sessions...');
    fireEvent.change(searchInput, { target: { value: '[invalid' } });

    // Check the includes-search fallback (nothing matches)
    expect(screen.getByText('No matching sessions')).toBeInTheDocument();
  });

  it('shows all sessions again when the search query is cleared', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Open the dropdown
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Type a search query
    const searchInput = screen.getByPlaceholderText('Search sessions...');
    await user.type(searchInput, 'API');

    // Check the filtering inside the dropdown
    const dropdown = document.querySelector('.max-h-80');
    expect(within(dropdown as HTMLElement).queryByText('First Chat')).not.toBeInTheDocument();

    // Clear the search query
    await user.clear(searchInput);

    // Check that every session is shown again inside the dropdown
    expect(within(dropdown as HTMLElement).getByText('First Chat')).toBeInTheDocument();
    expect(within(dropdown as HTMLElement).getByText('Second Chat')).toBeInTheDocument();
    expect(within(dropdown as HTMLElement).getByText('API Discussion')).toBeInTheDocument();
  });

  it('clears the search query when a session is selected', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    // Open the dropdown
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Type a search query
    const searchInput = screen.getByPlaceholderText('Search sessions...');
    await user.type(searchInput, 'Second');

    // Select a session inside the dropdown
    const dropdown = document.querySelector('.max-h-80');
    const sessionButtons = within(dropdown as HTMLElement).getAllByRole('button');
    const secondChatButton = sessionButtons.find(
      button => button.textContent?.includes('Second Chat')
    );
    await user.click(secondChatButton!);

    // Reopen the dropdown
    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Check that the search query was cleared
    expect(screen.getByPlaceholderText('Search sessions...')).toHaveValue('');
  });
});

describe('SessionHeader - grouping by date', () => {
  it('shows each session under the correct group label', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    // Check the group labels
    expect(screen.getByText('Today')).toBeInTheDocument();
    expect(screen.getByText('Yesterday')).toBeInTheDocument();
    expect(screen.getByText('Past week')).toBeInTheDocument();

    // Empty groups are not shown
    expect(screen.queryByText('Past month')).not.toBeInTheDocument();
    expect(screen.queryByText('Past year')).not.toBeInTheDocument();
  });

  it('keeps the grouping after search filtering', async () => {
    const user = userEvent.setup();
    render(<SessionHeader />, { wrapper: QueryWrapper });

    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));
    await user.type(screen.getByPlaceholderText('Search sessions...'), 'API');

    // Only the groups of the filtered sessions are shown
    expect(screen.getByText('Past week')).toBeInTheDocument();
    expect(screen.queryByText('Today')).not.toBeInTheDocument();
  });

  it('puts sessions without updatedAt in the Past year group', async () => {
    const user = userEvent.setup();
    mockSessionCtxValue.sessions = [
      ...mockSessions,
      { id: 'session-4', title: 'Old Session', updatedAt: undefined as unknown as Date, createdAt: daysAgo(400), messageCount: 1 },
    ];
    render(<SessionHeader />, { wrapper: QueryWrapper });

    await user.click(screen.getByRole('button', { name: /Past Conversations/i }));

    expect(screen.getByText('Past year')).toBeInTheDocument();
    expect(screen.getByText('Old Session')).toBeInTheDocument();
  });
});

// Model and IDE context moved into the header; their own suites cover their providers.
vi.mock('../ChatInput/ModelTag', () => ({ ModelTag: () => null }));
vi.mock('../ChatInput/IdeSelectionTag', () => ({ IdeSelectionTag: () => null }));
