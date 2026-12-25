import type { KeyboardEvent, ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { INSERT_INTO_COMPOSER_EVENT } from '@/pages/ChatPage/ChatInput/composerEvents';
import { InputModeValues } from '@/types/chatInput';
import type { NativeCommand } from '@/shared';

const chat = vi.hoisted(() => ({
  harness: 'native', input: '', sendMessage: vi.fn(), send: vi.fn(),
}));

vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({ getMessages: () => [], isStreaming: false, sendMessage: chat.sendMessage }),
}));
vi.mock('@/contexts/ChatInputStateContext', () => ({
  useChatInputState: () => ({ input: chat.input, setInput: vi.fn() }),
}));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSession: null, currentSessionId: null, workingDirectory: '/work', inputMode: 'ask_before_edit' }),
}));
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings: { harness: chat.harness } }) }));
vi.mock('@/contexts/CliConfigContext', () => ({
  useCliConfig: () => ({
    controlResponse: chat.harness === 'native' ? null : {
      response: { response: { commands: [{ name: 'init', description: 'Write a CLAUDE.md' }], models: [] } },
    },
    revalidate: vi.fn(),
  }),
}));
vi.mock('@/contexts/NativeTasksContext', () => ({ useNativeTasks: () => null }));
vi.mock('@/pages/ChatPage/taskBoard/useOpenChatTasks', () => ({ useOpenChatTasks: () => undefined }));
vi.mock('@/hooks/useCurrentModel', () => ({ useCurrentModel: () => 'default' }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send: chat.send, isConnected: true }) }));

import { CommandPaletteProvider } from '../CommandPaletteProvider';
import { useCommandPalette } from '../hooks/useCommandPalette';

const command = (name: string, description = ''): NativeCommand =>
  ({ name, description, body: `Do the ${name} work.`, problem: null });

/** The panel's list in a chat whose user has the commands `/test-app` and `/test`, and one skill. */
async function openList(harness: 'native' | 'claude') {
  chat.harness = harness;
  const client = new QueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}><CommandPaletteProvider>{children}</CommandPaletteProvider></QueryClientProvider>
  );
  const onChange = vi.fn();
  const { result } = renderHook(() => useCommandPalette({ onChange, textareaRef: { current: null } }), { wrapper });
  const list = () => result.current.filteredSections.map(section => [section.title, section.items.map(item => item.label)] as const);
  await waitFor(() => expect(list().flatMap(([, rows]) => rows)).toContain('/review-changes'));
  return {
    list,
    type: (text: string) => { chat.input = text; act(() => result.current.detectSlashCommand(text)); },
    enter: () => act(() => {
      result.current.handleSlashKeyDown({
        key: 'Enter', shiftKey: false, nativeEvent: { isComposing: false }, preventDefault: vi.fn(),
      } as unknown as KeyboardEvent<HTMLElement>, chat.input);
    }),
  };
}

beforeEach(() => {
  chat.sendMessage.mockReset();
  chat.send.mockReset().mockResolvedValue({
    folder: '/commands', commands: [command('test-app'), command('test')], skills: [command('review-changes', 'Clear review of a change')],
  });
});

describe('the list a bare "/" opens', () => {
  it('has the commands and skills first in a built-in chat, and no row that is a button elsewhere', async () => {
    const panel = await openList('native');
    panel.type('/');
    const sections = panel.list();
    expect(sections[0]).toEqual(['Commands & skills', ['/goal', '/test-app', '/test', '/review-changes']]);
    expect(sections.map(([title]) => title)).toEqual(['Commands & skills', 'Context', 'Model', 'Support']);
    const rows = sections.flatMap(([, labels]) => labels);
    for (const elsewhere of ['Toggle sidebar', 'Open settings', 'Open Claude in the terminal', 'Write tests']) {
      expect(rows).not.toContain(elsewhere);
    }
  });

  it("has the agent's own commands first in a Claude Code chat, then the skills", async () => {
    const panel = await openList('claude');
    panel.type('/');
    const sections = panel.list();
    expect(sections.map(([title]) => title)).toEqual([
      "The agent's commands", 'Commands & skills', 'Context', 'Quick requests', 'Model', 'Customize', 'Support',
    ]);
    expect(sections[0][1]).toEqual(expect.arrayContaining(['/clear', '/init']));
    // The user's own commands run on the built-in agent only.
    expect(sections[1][1]).toEqual(['/review-changes']);
    expect(sections[5][1]).toContain('Open Claude in the terminal');
  });
});

describe('typing after the "/"', () => {
  it('runs the command that has the name, not a longer one or a quick request', async () => {
    const inserted = vi.fn();
    window.addEventListener(INSERT_INTO_COMPOSER_EVENT, inserted);
    const panel = await openList('native');
    panel.type('/test');
    expect(panel.list()).toEqual([
      ['Commands & skills', ['/test', '/test-app']],
      ['Quick requests', ['Write tests']],
    ]);
    panel.enter();
    window.removeEventListener(INSERT_INTO_COMPOSER_EVENT, inserted);
    expect(chat.sendMessage).toHaveBeenCalledWith('Do the test work.', InputModeValues.ASK_BEFORE_EDIT);
    expect(inserted).not.toHaveBeenCalled();
  });

  it.each([
    ['/clear', 'Stop and start a new chat (/clear)'],
    ['/compact', 'Compact context'],
    ['/resume', 'Resume conversation'],
    ['/config', 'Open settings'],
    ['/help', 'Guide'],
  ])('takes %s to the row it names, whatever a description says', async (typed, row) => {
    const panel = await openList('native');
    panel.type(typed);
    expect(panel.list()[0][1][0]).toBe(row);
  });

  it('names the work in the background as the chat does: subtasks on the built-in agent', async () => {
    const native = await openList('native');
    for (const typed of ['/subtasks', '/tasks', '/workflows']) {
      native.type(typed);
      expect(native.list()[0]).toEqual(['Context', ['Subtasks']]);
    }
    const claude = await openList('claude');
    claude.type('/workflows');
    expect(claude.list()[0]).toEqual(['Context', ['Background tasks']]);
  });
});
