import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import type { ReactNode } from 'react';
import { AppShellContext, type AppShellValue } from '@/components/AppShell/AppShellContext';
import type { ProjectsList } from '@/hooks/useProjectsList';
import { SHELL_HEADER_HEIGHT, CHAT_HEADER_HEIGHT, useChatHeaderHeight } from '../layout';

/**
 * SessionHeader inside the app shell is the quiet row of board 2A: the session's
 * title, a chip naming the project, and the controls the top bar already had.
 * What the rail owns (the session dropdown, the project switcher, new chat, the
 * brand) is not drawn. Outside a shell it is the old toolbar; that is
 * SessionHeader.test.tsx's business.
 */

let sessionCtx: { currentSession: { title: string } | null; currentSessionId: string | null };
let dirCtx: { workingDirectory: string | null };

vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => sessionCtx }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => dirCtx, useWorkingDir: () => dirCtx }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ isStreaming: false, error: null }) }));
vi.mock('@/notifications', () => ({ useNotificationSound: () => ({ selection: 'none' }) }));
vi.mock('@/hooks', () => ({ useDocumentTitle: () => undefined }));
vi.mock('@/hooks/useChatHarness', () => ({ agentName: () => 'Claude', useChatHarness: () => 'claude' }));
// The controls on the right have their own suites and providers.
vi.mock('../ChatInput/ModelTag', () => ({ ModelTag: () => <span data-testid="model-tag" /> }));
vi.mock('../SessionHeader/dock/Dock', () => ({ Dock: () => <span data-testid="dock" /> }));
vi.mock('../SessionHeader/dock/OverflowMenu', () => ({ OverflowMenu: () => <span data-testid="overflow" /> }));
vi.mock('@/components/ConversationTools/ConversationToolsButton', () => ({ ConversationToolsButton: () => <span data-testid="tools" /> }));
// What the toolbar draws and the shell header must not.
vi.mock('../SessionHeader/SessionDropdown', () => ({ SessionDropdown: () => <div data-testid="session-dropdown" /> }));
vi.mock('../SessionHeader/WorkingDirDropdown', () => ({ WorkingDirDropdown: () => <div data-testid="working-dir-dropdown" /> }));
vi.mock('../SessionHeader/NewTabButton', () => ({ NewTabButton: () => <div data-testid="new-tab-button" /> }));

import { SessionHeader } from '../SessionHeader';

const projects = (over: Partial<ProjectsList> = {}): ProjectsList => ({
  projects: [], setProjects: vi.fn(), homeDir: null, userName: null, favoritePaths: [], setFavoritePaths: vi.fn(),
  projectMeta: [], setProjectMeta: vi.fn(), isLoading: false, loadFailed: false, ...over,
});

function inShell(children: ReactNode, over: Partial<AppShellValue> = {}) {
  const value: AppShellValue = {
    railVisible: true, narrow: false, toggleRail: vi.fn(), showRail: vi.fn(), hideRail: vi.fn(),
    railId: 'rail', projects: projects(), ...over,
  };
  render(<AppShellContext.Provider value={value}>{children}</AppShellContext.Provider>);
  return value;
}

beforeEach(() => {
  sessionCtx = { currentSession: { title: 'Search should rank short labels first' }, currentSessionId: 's1' };
  dirCtx = { workingDirectory: '/home/me/ai-bridge' };
});

describe('SessionHeader inside the app shell', () => {
  it('titles the screen with the session and names the project in a chip', () => {
    inShell(<SessionHeader />);
    expect(screen.getByRole('heading', { level: 1, name: 'Search should rank short labels first' })).toBeInTheDocument();
    const chip = screen.getByText('ai-bridge');
    expect(chip.closest('span[title]')).toHaveAttribute('title', '/home/me/ai-bridge');
    // Said to assistive technology too, not just implied by position.
    expect(screen.getByText('Project:', { exact: false })).toHaveClass('sr-only');
  });

  it('shows the project\'s alias, as the selector does, when one is set', () => {
    inShell(<SessionHeader />, {
      projects: projects({
        projects: [{ name: 'ai-bridge', path: '/home/me/ai-bridge', sessionCount: 1, lastModified: '', createdAt: '' }],
        projectMeta: [{ path: '/home/me/ai-bridge', name: 'Bridge' }],
      }),
    });
    expect(screen.getByText('Bridge')).toBeInTheDocument();
    expect(screen.queryByText('ai-bridge')).not.toBeInTheDocument();
  });

  it('calls a conversation with no title yet a new chat, and leaves the chip off with no project', () => {
    sessionCtx = { currentSession: null, currentSessionId: null };
    dirCtx = { workingDirectory: null };
    inShell(<SessionHeader />);
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('New chat');
    expect(screen.queryByText('Project:', { exact: false })).not.toBeInTheDocument();
  });

  it('does not draw what the rail owns: the dropdown, the project switcher, new tab, the brand', () => {
    inShell(<SessionHeader />);
    expect(screen.queryByTestId('session-dropdown')).not.toBeInTheDocument();
    expect(screen.queryByTestId('working-dir-dropdown')).not.toBeInTheDocument();
    expect(screen.queryByTestId('new-tab-button')).not.toBeInTheDocument();
    expect(screen.queryByText('Claude')).not.toBeInTheDocument();
  });

  it('keeps the controls the top bar had, except the model, which is a chip in the composer now', () => {
    inShell(<SessionHeader />);
    for (const id of ['tools', 'dock', 'overflow']) {
      expect(screen.getByTestId(id)).toBeInTheDocument();
    }
    expect(screen.queryByTestId('model-tag')).not.toBeInTheDocument();
  });

  it('draws the sidebar toggle only while the rail is away, and it brings the rail back', () => {
    const docked = inShell(<SessionHeader />);
    expect(screen.queryByRole('button', { name: /sidebar/i })).not.toBeInTheDocument();
    expect(docked.toggleRail).not.toHaveBeenCalled();
    document.body.innerHTML = '';

    const away = inShell(<SessionHeader />, { railVisible: false });
    fireEvent.click(screen.getByRole('button', { name: 'Show sidebar' }));
    expect(away.toggleRail).toHaveBeenCalledTimes(1);
  });
});

describe('the header height the chat hangs its layout from', () => {
  function Probe() {
    return <span data-testid="height">{useChatHeaderHeight()}</span>;
  }

  it('is the shell\'s single row inside a shell and the two-row toolbar outside one', () => {
    render(<Probe />);
    expect(screen.getByTestId('height')).toHaveTextContent(String(CHAT_HEADER_HEIGHT));
    document.body.innerHTML = '';
    inShell(<Probe />);
    expect(screen.getByTestId('height')).toHaveTextContent(String(SHELL_HEADER_HEIGHT));
    expect(SHELL_HEADER_HEIGHT).toBeLessThan(CHAT_HEADER_HEIGHT);
  });
});
