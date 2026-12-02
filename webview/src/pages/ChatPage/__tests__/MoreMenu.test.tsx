import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState, type ReactNode } from 'react';
import { QueryClientProvider } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { MoreMenu } from '../SessionHeader/MoreMenu';
import { closePanels, isPanelOpen } from '../panels/panelState';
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

beforeEach(() => {
  closePanels();
  mockSend.mockReset();
  mockSettingsValue = { settings: {}, updateSettingWithScope: vi.fn() };
});

describe('the ⋮ menu of the top bar', () => {
  it('draws nothing beside ⋮ for a dock layout an older version saved', () => {
    mockSettingsValue.settings.dockLayout = { order: [], visible: ['newTab', 'terminal', 'files', 'git', 'preview', 'mcpServers'] };
    renderMenu();
    for (const name of ['Open New Tab', 'Terminal', 'Files', 'Git', 'Browser preview', 'MCP Servers', 'Export as Markdown', 'Search conversations and bookmarks']) {
      expect(screen.queryByRole('button', { name })).not.toBeInTheDocument();
    }
  });

  it('holds the panels, the chat tools and the resources in one plain menu, and nothing the user menu has', async () => {
    const user = userEvent.setup();
    renderMenu('claude');
    await user.click(screen.getByRole('button', { name: 'More' }));
    const menu = screen.getByRole('menu', { name: 'More' });
    const names = Array.from(menu.querySelectorAll<HTMLElement>('[role^="menuitem"]')).map((item) => item.textContent);
    expect(names).toEqual([
      'Changes',
      'Canvas',
      'Notes',
      expect.stringMatching(/^Terminal/),
      'Files',
      'Git',
      'Browser preview',
      'Search conversations and bookmarks',
      'Export as Markdown',
      'Import built-in chat',
      'Resources & tasks',
    ]);
    // A switch for each panel; no drag handle, no eye, no second copy of the user menu.
    expect(within(menu).getAllByRole('menuitemcheckbox')).toHaveLength(7);
    expect(within(menu).getAllByRole('separator')).toHaveLength(2);
    for (const gone of ['Drag to rearrange', 'Add to dock', 'Remove from dock']) {
      expect(within(menu).queryByTitle(gone)).not.toBeInTheDocument();
    }
    for (const gone of ['Settings', 'MCP Servers', 'Scheduled messages', 'Background tasks', 'Task board', 'Open New Tab']) {
      expect(within(menu).queryByText(gone)).not.toBeInTheDocument();
    }
  });

  it("adds the built-in agent's own tools for a built-in chat", async () => {
    const user = userEvent.setup();
    renderMenu('native');
    await user.click(screen.getByRole('button', { name: 'More' }));
    const menu = screen.getByRole('menu', { name: 'More' });
    for (const name of ['File checkpoints', 'Compact context', 'AI Bridge event records', 'Export built-in chat']) {
      expect(within(menu).getByRole('menuitem', { name })).toBeInTheDocument();
    }
    // The engine has advertised neither here, so the two wait for it.
    expect(within(menu).getByRole('menuitem', { name: 'File checkpoints' })).toBeDisabled();
    expect(within(menu).getByRole('menuitem', { name: 'Compact context' })).toBeDisabled();
  });

  it("shows on a panel's row whether that panel is open, and its row opens and closes it", async () => {
    const user = userEvent.setup();
    renderMenu();
    await user.click(screen.getByRole('button', { name: 'More' }));
    expect(screen.getByRole('menuitemcheckbox', { name: 'Git' })).toHaveAttribute('aria-checked', 'false');
    await user.click(screen.getByRole('menuitemcheckbox', { name: 'Git' }));
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(isPanelOpen('git')).toBe(true);
    await user.click(screen.getByRole('button', { name: 'More' }));
    expect(screen.getByRole('menuitemcheckbox', { name: 'Git' })).toHaveAttribute('aria-checked', 'true');
    await user.click(screen.getByRole('menuitemcheckbox', { name: 'Git' }));
    expect(isPanelOpen('git')).toBe(false);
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
