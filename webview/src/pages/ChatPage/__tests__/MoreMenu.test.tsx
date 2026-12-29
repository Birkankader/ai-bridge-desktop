import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState, type ReactNode } from 'react';
import { QueryClientProvider } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { chatMenuItems, MoreMenu } from '../SessionHeader/MoreMenu';
import { isPanelOpen, resetPanelLayout, setPanelDock } from '../panels/panelState';
import { ChatHarnessContext } from '@/hooks/useChatHarness';

const mockSend = vi.fn();
let mockSettingsValue: { settings: Record<string, unknown>; updateSettingWithScope: ReturnType<typeof vi.fn> };

vi.mock('../../../contexts/SessionContext', () => {
  const value = { currentSessionId: 'session-1', currentSession: { id: 'session-1', title: 'First Chat' } };
  return { useSessionContext: () => value, useSessionContextOrNull: () => value };
});
vi.mock('../../../contexts/SettingsContext', () => ({ useSettings: () => mockSettingsValue }));
vi.mock('../../../contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send: mockSend, subscribe: vi.fn(() => vi.fn()), isConnected: true }),
}));
vi.mock('react-router-dom', () => ({
  useNavigate: () => vi.fn(),
  useLocation: () => ({ pathname: '/' }),
  useParams: () => ({}),
}));
vi.mock('../../../contexts/WorkingDirContext', () => {
  const value = { workingDirectory: '/test', setWorkingDirectory: vi.fn(), rootDir: '/test' };
  return { useWorkingDir: () => value, useWorkingDirOrNull: () => value };
});
vi.mock('../../../contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({ messages: [], isStreaming: false, error: null, streamingMessageId: null }),
}));

// The resources button under the menu reads usage through a QueryClient.
function QueryWrapper({ children }: { children: ReactNode }) {
  const [client] = useState(() => createTestQueryClient());
  return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}

const renderMenu = (harness?: string) => render(
  harness
    ? <ChatHarnessContext.Provider value={harness as never}><MoreMenu /></ChatHarnessContext.Provider>
    : <MoreMenu />,
  { wrapper: QueryWrapper },
);

const PANELS = ['Changes', 'Canvas', 'Notes', expect.stringMatching(/^Terminal/), 'Files', 'Preview'];
const rowsOf = (menu: HTMLElement) => Array.from(menu.querySelectorAll<HTMLElement>('[role^="menuitem"]')).map((item) => item.textContent);
/** The captions, in order: text over a group, never an item. */
const captionsOf = (menu: HTMLElement) => Array.from(menu.querySelectorAll<HTMLElement>('[role="presentation"]')).map((item) => item.textContent);

beforeEach(() => {
  window.localStorage.clear();
  resetPanelLayout();
  mockSend.mockReset();
  mockSettingsValue = { settings: {}, updateSettingWithScope: vi.fn() };
});

describe('the ⋮ menu of the top bar', () => {
  it('draws nothing beside ⋮ for a dock layout an older version saved', () => {
    mockSettingsValue.settings.dockLayout = { order: [], visible: ['newTab', 'terminal', 'files', 'git', 'preview', 'mcpServers'] };
    renderMenu();
    for (const name of ['Open New Tab', 'Terminal', 'Files', 'Preview', 'MCP Servers', 'Export as Markdown', 'Search conversations and bookmarks']) {
      expect(screen.queryByRole('button', { name })).not.toBeInTheDocument();
    }
  });

  it("holds the chat's own rows under captions, and nothing the user menu or the side dock's tabs have", async () => {
    const user = userEvent.setup();
    renderMenu('claude');
    await user.click(screen.getByRole('button', { name: 'More' }));
    const menu = screen.getByRole('menu', { name: 'More' });
    expect(captionsOf(menu)).toEqual(['This chat', 'Export and import', 'Diagnostics']);
    expect(rowsOf(menu)).toEqual([
      'Search conversations and bookmarks',
      'Export as Markdown',
      'Import a chat from a file',
      'Running chats & resources',
    ]);
    // The panels stand as tabs beside the chat; no drag handle, no eye, no second copy of the user menu.
    expect(within(menu).queryByRole('menuitemcheckbox')).not.toBeInTheDocument();
    expect(within(menu).getAllByRole('separator')).toHaveLength(2);
    for (const gone of ['Drag to rearrange', 'Add to dock', 'Remove from dock']) {
      expect(within(menu).queryByTitle(gone)).not.toBeInTheDocument();
    }
    for (const gone of ['Settings', 'MCP Servers', 'Scheduled messages', 'Background tasks', 'Subtasks', 'Open New Tab']) {
      expect(within(menu).queryByText(gone)).not.toBeInTheDocument();
    }
  });

  it('lists the panels last while they are docked at the foot, where no tab names them', async () => {
    const user = userEvent.setup();
    setPanelDock('bottom');
    renderMenu('claude');
    await user.click(screen.getByRole('button', { name: 'More' }));
    const menu = screen.getByRole('menu', { name: 'More' });
    expect(captionsOf(menu)).toEqual(['This chat', 'Export and import', 'Diagnostics', 'Panels']);
    expect(rowsOf(menu).slice(4)).toEqual(PANELS);
    expect(within(menu).getAllByRole('menuitemcheckbox')).toHaveLength(6);
  });

  it('offers the command palette the panels wherever they are docked, and nothing once the chat is gone', () => {
    const { unmount } = renderMenu('claude');
    const labels = () => chatMenuItems().flatMap((entry) => ('onSelect' in entry ? [entry.label] : []));
    expect(labels()).toEqual(['Search conversations and bookmarks', 'Export as Markdown', 'Import a chat from a file', 'Running chats & resources', ...PANELS]);
    unmount();
    expect(chatMenuItems()).toEqual([]);
  });

  it("adds the built-in agent's own tools for a built-in chat", async () => {
    const user = userEvent.setup();
    renderMenu('native');
    await user.click(screen.getByRole('button', { name: 'More' }));
    const menu = screen.getByRole('menu', { name: 'More' });
    expect(captionsOf(menu)).toEqual(['This chat', 'Export and import', 'Diagnostics']);
    expect(rowsOf(menu)).toEqual([
      'Search conversations and bookmarks',
      'File checkpoints',
      'Compact context',
      'Export as Markdown',
      'Export as an AI Bridge file',
      'Import a chat from a file',
      'Running chats & resources',
      'Look at a turn step by step',
      'Raw records (JSON)',
    ]);
    // The engine has advertised neither here, so the two wait for it.
    expect(within(menu).getByRole('menuitem', { name: 'File checkpoints' })).toBeDisabled();
    expect(within(menu).getByRole('menuitem', { name: 'Compact context' })).toBeDisabled();
  });

  it("shows on a panel's row whether that panel is open, and its row opens and closes it", async () => {
    const user = userEvent.setup();
    setPanelDock('bottom');
    renderMenu();
    await user.click(screen.getByRole('button', { name: 'More' }));
    expect(screen.getByRole('menuitemcheckbox', { name: 'Changes' })).toHaveAttribute('aria-checked', 'false');
    await user.click(screen.getByRole('menuitemcheckbox', { name: 'Changes' }));
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(isPanelOpen('changes')).toBe(true);
    await user.click(screen.getByRole('button', { name: 'More' }));
    expect(screen.getByRole('menuitemcheckbox', { name: 'Changes' })).toHaveAttribute('aria-checked', 'true');
    await user.click(screen.getByRole('menuitemcheckbox', { name: 'Changes' }));
    expect(isPanelOpen('changes')).toBe(false);
  });

  it('supports keyboard traversal and restores focus on Escape', async () => {
    const user = userEvent.setup();
    renderMenu('claude');
    await user.click(screen.getByRole('button', { name: 'More' }));
    const items = Array.from(screen.getByRole('menu', { name: 'More' }).querySelectorAll<HTMLElement>('[role^="menuitem"]'));
    expect(items[0]).toHaveFocus();
    await user.keyboard('{ArrowDown}');
    expect(items[1]).toHaveFocus();
    await user.keyboard('{End}');
    expect(items[items.length - 1]).toHaveFocus();
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'More' })).toHaveFocus();
    expect(mockSettingsValue.updateSettingWithScope).not.toHaveBeenCalled();
  });
});
