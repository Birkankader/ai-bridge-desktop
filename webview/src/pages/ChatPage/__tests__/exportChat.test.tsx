import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, renderHook, waitFor } from '@testing-library/react';
import { LoadedMessageType } from '@/dto/common';
import { MessageType } from '@/shared';
import type { LoadedMessageDto } from '@/types';
import { chatToMarkdown, exportFileName, requestChatExport, useExportChat } from '../exportChat';

const bridge = vi.hoisted(() => ({ send: vi.fn() }));
const toaster = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));
vi.mock('react-hot-toast', () => ({ default: toaster }));

const labels = { user: 'You', assistant: 'Assistant', tool: (name: string) => `Tool: ${name}`, result: 'Result' };

function entry(type: LoadedMessageType, content: unknown, uuid = crypto.randomUUID()): LoadedMessageDto {
  return { type, uuid, message: { role: type, content } } as unknown as LoadedMessageDto;
}
const user = (content: unknown) => entry(LoadedMessageType.User, content);
const assistant = (content: unknown) => entry(LoadedMessageType.Assistant, content);

describe('chatToMarkdown', () => {
  it('writes the conversation under one heading per turn', () => {
    expect(chatToMarkdown('A chat', [
      user('Hello'),
      assistant([{ type: 'text', text: 'Hi there.' }]),
      assistant([{ type: 'text', text: 'Anything else?' }]),
    ], labels)).toBe('# A chat\n\n## You\n\nHello\n\n## Assistant\n\nHi there.\n\nAnything else?\n');
  });

  it('keeps tool calls and results in the agent\'s turn, in fences their text cannot close', () => {
    const markdown = chatToMarkdown('', [
      assistant([{ type: 'tool_use', name: 'Bash', input: { command: 'ls' } }]),
      user([{ type: 'tool_result', content: 'a ``` b' }]),
      assistant([{ type: 'text', text: 'Done.' }]),
    ], labels);
    expect(markdown).toContain('## Assistant\n\n**Tool: Bash**\n\n```json\n{\n  "command": "ls"\n}\n```');
    expect(markdown).toContain('**Result**\n\n````text\na ``` b\n````');
    expect(markdown).not.toContain('## You');
    expect(markdown.match(/## Assistant/g)).toHaveLength(1);
  });

  it('reads a result made of parts', () => {
    const markdown = chatToMarkdown('', [user([{ type: 'tool_result', content: [{ type: 'text', text: 'one' }, { type: 'image' }, { type: 'text', text: 'two' }] }])], labels);
    expect(markdown).toContain('one\ntwo');
  });

  it('leaves out thinking, images, empty entries and everything that is not a message', () => {
    const markdown = chatToMarkdown('T', [
      assistant([{ type: 'thinking', thinking: 'secret plan' }]),
      user([{ type: 'image', source: { data: 'QUJD' } }]),
      user('   '),
      entry(LoadedMessageType.System, 'system note'),
    ], labels);
    expect(markdown).toBe('# T\n');
  });

  it('writes what the user typed, without what the app put around it', () => {
    const markdown = chatToMarkdown('', [user('<ide_opened_file>x.ts</ide_opened_file>real question')], labels);
    expect(markdown).toContain('real question');
    expect(markdown).not.toContain('ide_opened_file');
  });
});

describe('exportFileName', () => {
  it('makes a title a file name on every OS', () => {
    expect(exportFileName('fix: a/b\\c?')).toBe('fix a b c.md');
    expect(exportFileName('  ...  ')).toBe('chat.md');
    expect(exportFileName('')).toBe('chat.md');
    expect(exportFileName('Türkçe başlık')).toBe('Türkçe başlık.md');
    expect(exportFileName('x'.repeat(300))).toHaveLength(103);
  });
});

describe('useExportChat', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    bridge.send.mockResolvedValue({ status: 'saved', path: '/out/chat.md' });
  });

  afterEach(cleanup);

  const base = {
    sessionId: 's1' as string | null,
    title: 'My chat',
    messages: [user('Hello')],
    hasMoreOlder: false,
    oldestLoadedUuid: null as string | null,
    loadOlder: vi.fn(async () => {}),
  };

  it('sends the chat to the save dialog and says it is done', async () => {
    renderHook(() => useExportChat(base));
    act(() => requestChatExport());
    await waitFor(() => expect(toaster.success).toHaveBeenCalledWith('Chat exported'));
    expect(bridge.send).toHaveBeenCalledWith(
      MessageType.EXPORT_CHAT,
      { fileName: 'My chat.md', text: '# My chat\n\n## You\n\nHello\n' },
      expect.objectContaining({ timeout: expect.any(Number) }),
    );
  });

  it('says nothing when the user cancels the dialog', async () => {
    bridge.send.mockResolvedValue({ status: 'cancelled' });
    renderHook(() => useExportChat(base));
    await act(async () => {
      requestChatExport();
      await Promise.resolve();
    });
    await waitFor(() => expect(bridge.send).toHaveBeenCalled());
    expect(toaster.success).not.toHaveBeenCalled();
    expect(toaster.error).not.toHaveBeenCalled();
  });

  it('says why when it failed', async () => {
    bridge.send.mockResolvedValue({ status: 'error', error: 'disk full' });
    const quiet = vi.spyOn(console, 'error').mockImplementation(() => {});
    renderHook(() => useExportChat(base));
    act(() => requestChatExport());
    await waitFor(() => expect(toaster.error).toHaveBeenCalledWith('Could not export the chat: disk full'));
    quiet.mockRestore();
  });

  it('does nothing in a chat that has no id yet', async () => {
    renderHook(() => useExportChat({ ...base, sessionId: null }));
    await act(async () => {
      requestChatExport();
      await Promise.resolve();
    });
    expect(bridge.send).not.toHaveBeenCalled();
  });

  it('loads the older pages first, so the export is the whole chat', async () => {
    const older = user('Older');
    const pages: typeof base = { ...base, hasMoreOlder: true, oldestLoadedUuid: 'cursor-1' };
    const view = renderHook((props: typeof base) => useExportChat(props), { initialProps: pages });
    const loadOlder = pages.loadOlder.mockImplementation(async () => {
      view.rerender({ ...pages, messages: [older, ...base.messages], hasMoreOlder: false, oldestLoadedUuid: older.uuid ?? null });
    });
    act(() => requestChatExport());
    await waitFor(() => expect(bridge.send).toHaveBeenCalled());
    expect(loadOlder).toHaveBeenCalledWith('s1', 'cursor-1');
    expect((bridge.send.mock.calls[0][1] as { text: string }).text).toContain('Older\n\nHello');
    loadOlder.mockReset();
  });
});
