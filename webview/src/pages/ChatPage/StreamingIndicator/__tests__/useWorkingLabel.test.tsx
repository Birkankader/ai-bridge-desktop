import type { ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { renderHook } from '@testing-library/react';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto, NativeToolProjection } from '@/types';
import { AwaitingApprovalToolContext } from '../../message-renderers/ToolRenderers/common/awaitingApproval';
import { useWorkingLabel } from '../useWorkingLabel';

vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: 'C:/work/app' }) }));

const user = { uuid: 'u', type: LoadedMessageType.User, message: { role: MessageRole.User, content: 'go' } } as LoadedMessageDto;

function native(id: string, name: string, args: Record<string, unknown>, status: NativeToolProjection['status'] = 'running'): LoadedMessageDto {
  return { uuid: id, type: LoadedMessageType.Assistant, runtimeId: 'native', nativeTool: { toolCallId: id, name, arguments: args, status } } as LoadedMessageDto;
}

function reply(content: unknown, isStreaming = true): LoadedMessageDto {
  return { uuid: 'r', type: LoadedMessageType.Assistant, isStreaming, message: { role: MessageRole.Assistant, content } } as unknown as LoadedMessageDto;
}

function label(messages: LoadedMessageDto[], { active = true, waiting = null as string | null } = {}) {
  const wrapper = ({ children }: { children: ReactNode }) => (
    <AwaitingApprovalToolContext.Provider value={waiting}>{children}</AwaitingApprovalToolContext.Provider>
  );
  return renderHook(() => useWorkingLabel(messages, active), { wrapper }).result.current;
}

describe('useWorkingLabel', () => {
  it('names the step that runs', () => {
    expect(label([user, native('a', 'read_file', { path: 'a.ts' }, 'done'), native('b', 'run_command', { command: 'mvn test' })])).toBe('Running mvn test');
    expect(label([user, reply([{ type: 'tool_use', id: 't', name: 'Grep', input: { pattern: 'cacerts' } }])])).toBe('Searching for cacerts');
  });

  it('shortens a long command and leaves the ellipsis to the line', () => {
    expect(label([user, native('b', 'run_command', { command: 'x'.repeat(200) })])).toBe(`Running ${'x'.repeat(72)}`);
  });

  it('counts the steps that run together', () => {
    expect(label([user, native('a', 'read_file', { path: 'a.ts' }), native('b', 'read_file', { path: 'b.ts' })])).toBe('2 steps running');
  });

  it('says that the answer is being written', () => {
    expect(label([user, reply('The build works.')])).toBe('Writing the reply');
    expect(label([user, reply([{ type: 'text', text: 'Done' }])])).toBe('Writing the reply');
  });

  it('leaves the word thinking when nothing runs, a card waits, or the call is an earlier turn\'s', () => {
    expect(label([user, native('a', 'read_file', { path: 'a.ts' }, 'done')])).toBeUndefined();
    expect(label([user, native('p', 'update_plan', {})])).toBeUndefined();
    expect(label([user, native('b', 'run_command', { command: 'rm' })], { waiting: 'b' })).toBeUndefined();
    expect(label([native('old', 'run_command', { command: 'sleep' }), user])).toBeUndefined();
    expect(label([user, native('b', 'run_command', { command: 'ls' })], { active: false })).toBeUndefined();
  });
});
