import { describe, it, expect } from 'vitest';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';
import { groupStepRuns, isStepOnlyMessage } from '../groupStepRuns';

function assistant(uuid: string, ...blocks: Array<Record<string, unknown>>): LoadedMessageDto {
  return { uuid, type: LoadedMessageType.Assistant, message: { role: MessageRole.Assistant, content: blocks } } as unknown as LoadedMessageDto;
}
const tool = (id: string, name = 'Read') => ({ type: 'tool_use', id, name, input: {} });
const text = (value: string) => ({ type: 'text', text: value });
const user = (uuid: string) => ({ uuid, type: LoadedMessageType.User, message: { role: MessageRole.User, content: 'hi' } }) as unknown as LoadedMessageDto;

describe('isStepOnlyMessage', () => {
  it('is true for an assistant entry of nothing but step tools', () => {
    expect(isStepOnlyMessage(assistant('a', tool('1'), tool('2', 'Bash')))).toBe(true);
  });

  it('is false for prose, thinking, the full-card tools, API errors and other roles', () => {
    expect(isStepOnlyMessage(assistant('a', text('hello')))).toBe(false);
    expect(isStepOnlyMessage(assistant('a', tool('1'), text('and then')))).toBe(false);
    expect(isStepOnlyMessage(assistant('a', { type: 'thinking', thinking: '...' }))).toBe(false);
    expect(isStepOnlyMessage(assistant('a', tool('1', 'AskUserQuestion')))).toBe(false);
    expect(isStepOnlyMessage({ ...assistant('a', tool('1')), isApiErrorMessage: true })).toBe(false);
    expect(isStepOnlyMessage(user('u'))).toBe(false);
    expect(isStepOnlyMessage({ uuid: 'e', type: LoadedMessageType.Assistant, message: { role: MessageRole.Assistant, content: [] } } as unknown as LoadedMessageDto)).toBe(false);
  });
});

describe('groupStepRuns', () => {
  it('folds each run of step-only entries into one card and leaves the rest as rows, in order', () => {
    const a1 = assistant('a1', tool('1'));
    const a2 = assistant('a2', tool('2'), tool('3'));
    const prose = assistant('p', text('done'));
    const a3 = assistant('a3', tool('4'));
    const items = groupStepRuns([a1, a2, prose, a3]);

    expect(items.map(item => item.kind)).toEqual(['steps', 'message', 'steps']);
    expect(items[0]).toMatchObject({ kind: 'steps', stepCount: 3 });
    expect(items[0].kind === 'steps' && items[0].messages).toEqual([a1, a2]);
    expect(items[1].kind === 'message' && items[1].message).toBe(prose);
    expect(items[2]).toMatchObject({ kind: 'steps', stepCount: 1 });
  });

  it('drops nothing and edits nothing', () => {
    const messages = [assistant('a1', tool('1')), user('u'), assistant('a2', tool('2'))];
    const items = groupStepRuns(messages);
    const flat = items.flatMap(item => (item.kind === 'steps' ? item.messages : [item.message]));
    expect(flat).toEqual(messages);
    expect(flat.every((message, index) => message === messages[index])).toBe(true);
  });

  it('is empty for no messages', () => {
    expect(groupStepRuns([])).toEqual([]);
  });
});
