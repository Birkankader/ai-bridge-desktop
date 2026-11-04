import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { projectNativeEvent } from '@/hooks/chatStream/nativeProjection';
import { MessageType, type EngineEvent, type EngineEventEnvelope } from '@/shared';
import { declinesSinceTheUser, UnattendedDeclines } from '../UnattendedDeclines';
import { SystemMessageRenderer } from '../message-renderers/SystemMessageRenderer';
import { ExportNativeChatButton, ImportNativeChatButton, useNativeChatTransfer } from '../SessionHeader/NativeChatTransferButtons';
import { ChatHarnessContext } from '@/hooks/useChatHarness';

const send = vi.hoisted(() => vi.fn());
const request = vi.hoisted(() => vi.fn());
const toasts = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toasts }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send, isConnected: true }) }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: request }) }));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: 'chat', workingDirectory: '/project' }),
}));

const frame = (seq: number, event: EngineEvent): EngineEventEnvelope => ({
  schemaVersion: 1, runtimeId: 'native', sessionId: 'chat', runId: 'run', seq,
  timestamp: '2026-11-03T00:00:00.000Z', event,
});
const decline = (seq: number, target: string) => frame(seq, {
  type: 'unattended_decline', toolCallId: `call-${seq}`, name: 'write_file', target,
});

beforeEach(() => {
  send.mockReset();
  request.mockReset();
  toasts.success.mockReset();
  toasts.error.mockReset();
});
afterEach(cleanup);

describe('what was declined with nobody there', () => {
  it('counts from the last turn the user started themselves', () => {
    const events = [
      frame(1, { type: 'turn_started', messageId: 'm1', content: 'a', origin: 'goal' }),
      decline(2, 'old.txt'),
      frame(3, { type: 'turn_started', messageId: 'm2', content: 'b' }),
      frame(4, { type: 'turn_started', messageId: 'm3', content: 'c', origin: 'goal' }),
      decline(5, 'new.txt'),
    ];
    expect(declinesSinceTheUser([{ nativeEvents: events }]).map(row => row.target)).toEqual(['new.txt']);
  });

  it('shows a compact list, says how many more, and stays away once dismissed', () => {
    const events = [1, 2, 3, 4, 5, 6, 7].map(seq => decline(seq, `file-${seq}.txt`));
    render(<UnattendedDeclines messages={[{ nativeEvents: events }]} />);
    expect(screen.getByText(/nobody was here: 7/)).toBeTruthy();
    expect(screen.getByText(/file-5\.txt/)).toBeTruthy();
    expect(screen.queryByText(/file-6\.txt/)).toBeNull();
    expect(screen.getByText('and 2 more')).toBeTruthy();
    fireEvent.click(screen.getByRole('button'));
    expect(document.querySelector('[data-unattended-declines]')).toBeNull();
  });

  // E3: the seq of a dismissal was compared with the seqs of whatever chat the window showed next.
  it('keeps a dismissal to its own chat', () => {
    const own = [decline(9, 'own.txt')];
    const other = [{ ...decline(4, 'other.txt'), sessionId: 'other-chat' }];
    const { rerender } = render(<UnattendedDeclines messages={[{ nativeEvents: own }]} />);
    fireEvent.click(screen.getByRole('button'));
    expect(document.querySelector('[data-unattended-declines]')).toBeNull();
    rerender(<UnattendedDeclines messages={[{ nativeEvents: other }]} />);
    expect(screen.getByText(/other\.txt/)).toBeTruthy();
    rerender(<UnattendedDeclines messages={[{ nativeEvents: own }]} />);
    expect(document.querySelector('[data-unattended-declines]')).toBeNull();
  });

  it('draws nothing when nothing was declined', () => {
    render(<UnattendedDeclines messages={[{ nativeEvents: [frame(1, { type: 'turn_started', messageId: 'm', content: 'x' })] }]} />);
    expect(document.querySelector('[data-unattended-declines]')).toBeNull();
  });
});

describe('the first turn in a folder', () => {
  it('names the rule files and opens the one clicked', () => {
    const files = ['/project/AGENTS.md', '/project/CLAUDE.md'];
    const messages = projectNativeEvent([], frame(1, { type: 'project_rules_notice', files }));
    const row = messages.find(message => message.nativeRulesNotice);
    render(<SystemMessageRenderer message={row!} />);
    expect(document.querySelector('[data-project-rules-notice]')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'CLAUDE.md' }));
    expect(send).toHaveBeenCalledWith(MessageType.OPEN_FILE, { filePath: '/project/CLAUDE.md', workingDir: '/project' });
  });
});

function ChatPageAnswers() {
  useNativeChatTransfer();
  return null;
}

describe('a built-in chat as one file', () => {
  it('is offered only in a chat of the built-in agent', () => {
    const { container, unmount } = render(<ChatHarnessContext.Provider value="claude"><ExportNativeChatButton /></ChatHarnessContext.Provider>);
    expect(container.querySelector('button')).toBeNull();
    unmount();
    request.mockResolvedValue({ status: 'ok' });
    render(<ChatHarnessContext.Provider value="native"><ChatPageAnswers /><ExportNativeChatButton /></ChatHarnessContext.Provider>);
    fireEvent.click(screen.getByRole('button'));
    expect(request).toHaveBeenCalledWith(
      MessageType.EXPORT_NATIVE_CHAT,
      { sessionId: 'chat', workingDir: '/project' },
      expect.objectContaining({ timeout: expect.any(Number) }),
    );
  });

  it('says nothing on a cancelled dialog and shows a refusal', async () => {
    request.mockResolvedValueOnce({ status: 'cancelled' });
    render(<><ChatPageAnswers /><ImportNativeChatButton /></>);
    fireEvent.click(screen.getByRole('button'));
    await waitFor(() => expect(request).toHaveBeenCalledTimes(1));
    expect(toasts.error).not.toHaveBeenCalled();
    expect(toasts.success).not.toHaveBeenCalled();
    request.mockResolvedValueOnce({ status: 'error', error: 'not a chat' });
    fireEvent.click(screen.getByRole('button'));
    await waitFor(() => expect(toasts.error).toHaveBeenCalledTimes(1));
    expect(String(toasts.error.mock.calls[0][0])).toContain('not a chat');
  });
});
