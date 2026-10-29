/**
 * No ACP harness takes extra roots, so the linked projects of a workspace reach only Claude Code. A
 * chat on a harness is not offered projects to link from `@`, and the composer says, in one sentence,
 * that linked projects are used only with Claude Code: in the footer of the menu, and in a banner
 * above the composer when the window is a workspace's.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { SettingsProvider } from '@/contexts/SettingsContext';
import { ChatInputStateProvider } from '@/contexts/ChatInputStateContext';
import { ChatInputFocusProvider } from '@/contexts/ChatInputFocusContext';
import { ChatHarnessContext } from '@/hooks/useChatHarness';
import type { HarnessId } from '@/shared';
import { SessionState } from '@/types';
import { buildProjects } from '@/workspaces/projectTags';
import { ChatInput } from '../index';

const SENTENCE = "Linked projects are used only with Claude Code; this chat's agent works in the main project alone.";

const mocks = vi.hoisted(() => ({
  send: vi.fn(), subscribe: vi.fn(() => () => {}), inputRef: { current: '' },
  noop: vi.fn(), mentionParams: [] as Array<Record<string, unknown>>, mentionActive: false,
  workspaces: null as null | Record<string, unknown>,
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, subscribe: mocks.subscribe, isConnected: true }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDir: () => ({ workingDirectory: '/work/ai-bridge' }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({
  workingDirectory: '/work/ai-bridge', currentSessionId: 'session', sessionState: SessionState.Idle,
  inputMode: 'ask_before_edit', availableModes: ['ask_before_edit'], cycleInputMode: mocks.noop, setInputMode: mocks.noop,
}) }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({
  handleSubmit: mocks.noop, isStreaming: false, isBusy: false, stop: mocks.noop, error: null, prewarm: mocks.noop,
  reserveSessionId: () => 'reserved',
}) }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useWorkspacesOrNull: () => mocks.workspaces }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({
  settings: {}, overrides: [], updateSetting: mocks.noop, updateSettingWithScope: mocks.noop, refreshSettings: mocks.noop,
}) }));
vi.mock('@/hooks/useCurrentModel', () => ({ useCurrentModel: () => 'opus' }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: { response: { response: { models: [] } } } }) }));
vi.mock('@/commandPalette/hooks/useCommandPalette', () => ({ useCommandPalette: () => ({
  sections: [], showSlashCommands: false, handleSlashKeyDown: () => false, detectSlashCommand: mocks.noop,
  handleSlashButtonClick: mocks.noop, closePanel: mocks.noop,
}) }));
vi.mock('../hooks/useMention', () => ({
  useMention: (params: Record<string, unknown>) => {
    mocks.mentionParams.push(params);
    return {
      isActive: mocks.mentionActive, results: [], selectedIndex: 0, isLoading: false, groups: [], link: null,
      detectMention: mocks.noop, handleKeyDown: () => false, selectResult: mocks.noop, close: mocks.noop,
    };
  },
}));
vi.mock('../hooks/useInputHistory', () => ({ useInputHistory: () => ({ pushToHistory: mocks.noop, navigateUp: mocks.noop, navigateDown: mocks.noop, resetHistory: mocks.noop }) }));
vi.mock('@/hooks/useEditorContext', () => ({ useEditorContext: () => {} }));
vi.mock('@/hooks/useBackgroundTaskActions', () => ({ useBackgroundTaskActions: () => ({ runningCount: 0, cancelAllRunning: mocks.noop }) }));
vi.mock('@/components/ConfirmDialog/useConfirmDialog', () => ({ useConfirmDialog: () => ({ confirmDialog: null, confirm: mocks.noop }) }));
vi.mock('../ContextWindowTag', () => ({ ContextWindowTag: () => null }));
vi.mock('../IdeSelectionTag', () => ({ IdeSelectionTag: () => null }));
vi.mock('../ModelTag', () => ({ ModelTag: () => null }));
vi.mock('../AttachMenu', () => ({ AttachMenu: () => null }));
vi.mock('@/pages/ChatPage/ModelSwitchOverlay', () => ({ ModelSwitchOverlay: () => null, SWITCH_MODEL_EVENT: 'switch-model' }));

const projects = buildProjects(['/work/ai-bridge', '/work/site']);
const workspace = { id: 'w1', name: 'AI Bridge and site', mainProject: '/work/ai-bridge', linkedProjects: ['/work/site'] };
function workspaces(status: string, inWorkspace: boolean) {
  return {
    status,
    chatWorkspace: inWorkspace ? { workspace, projects } : null,
    windowWorkspace: inWorkspace ? { workspace, projects } : null,
    linkProject: vi.fn(),
  };
}

function mount(harness: HarnessId) {
  render(
    <QueryClientProvider client={createTestQueryClient()}><SettingsProvider>
      <ChatHarnessContext.Provider value={harness}>
        <ChatInputStateProvider inputRef={mocks.inputRef}><ChatInputFocusProvider>
          <ChatInput />
        </ChatInputFocusProvider></ChatInputStateProvider>
      </ChatHarnessContext.Provider>
    </SettingsProvider></QueryClientProvider>,
  );
}

const lastMention = () => mocks.mentionParams[mocks.mentionParams.length - 1];

beforeEach(() => {
  vi.clearAllMocks();
  mocks.mentionParams.length = 0;
  mocks.mentionActive = false;
  mocks.workspaces = null;
  mocks.send.mockResolvedValue({ status: 'ok' });
});

describe('a chat on a harness, in a workspace window', () => {
  it('keeps native attachments unavailable with an explanation', () => {
    mount('native');
    const attach = screen.getByRole('button', { name: 'Attach file' });
    expect(attach).toBeDisabled();
    expect(attach).toHaveAttribute('title', 'Attachments are not available with AI Bridge yet; ask it to read a project file.');
  });
  it('says above the composer that linked projects are used only with Claude Code', () => {
    mocks.workspaces = workspaces('ready', true);
    mount('opencode');
    expect(screen.getByText(SENTENCE)).toBeInTheDocument();
  });

  it('offers no project to link from @', () => {
    mocks.workspaces = workspaces('ready', true);
    mount('opencode');
    expect(lastMention().onLinkProject).toBeUndefined();
  });
});

describe('a chat on Claude Code, in the same window', () => {
  it('has no banner, and @ offers projects to link', () => {
    mocks.workspaces = workspaces('ready', true);
    mount('claude');
    expect(screen.queryByText(SENTENCE)).not.toBeInTheDocument();
    expect(lastMention().onLinkProject).toBeTypeOf('function');
  });
});

describe('a chat on a harness, in a project window', () => {
  beforeEach(() => {
    mocks.workspaces = workspaces('ready', false);
  });

  it('has no banner, because there are no linked projects to speak of', () => {
    mount('opencode');
    expect(screen.queryByText(SENTENCE)).not.toBeInTheDocument();
  });

  it('says it in the footer of the @ menu, in place of the group of projects it cannot link', () => {
    mocks.mentionActive = true;
    mount('opencode');
    expect(document.querySelector('[data-mention-note]')).toHaveTextContent(SENTENCE);
    expect(lastMention().onLinkProject).toBeUndefined();
  });

  it('shows no such footer for Claude Code', () => {
    mocks.mentionActive = true;
    mount('claude');
    expect(document.querySelector('[data-mention-note]')).toBeNull();
  });
});

describe('where the backend knows no workspaces', () => {
  it('a harness chat is exactly as it was: no banner, no footer', () => {
    mocks.workspaces = workspaces('unavailable', false);
    mocks.mentionActive = true;
    mount('opencode');
    expect(screen.queryByText(SENTENCE)).not.toBeInTheDocument();
    expect(document.querySelector('[data-mention-note]')).toBeNull();
  });

  it('...and without a workspaces provider at all', () => {
    mocks.mentionActive = true;
    mount('opencode');
    expect(document.querySelector('[data-mention-note]')).toBeNull();
  });
});
