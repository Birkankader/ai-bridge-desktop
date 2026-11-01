import { describe, it, expect } from 'vitest';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';
import { groupStepRuns, isStepOnlyMessage, mergeStepRunSummaries, summarizeStepRun } from '../groupStepRuns';

function assistant(uuid: string, ...blocks: Array<Record<string, unknown>>): LoadedMessageDto {
  return { uuid, type: LoadedMessageType.Assistant, message: { role: MessageRole.Assistant, content: blocks } } as unknown as LoadedMessageDto;
}
const tool = (id: string, name = 'Read') => ({ type: 'tool_use', id, name, input: {} });
const text = (value: string) => ({ type: 'text', text: value });
const user = (uuid: string) => ({ uuid, type: LoadedMessageType.User, message: { role: MessageRole.User, content: 'hi' } }) as unknown as LoadedMessageDto;

/** A tool call with its merged result, the shape the chat renders. */
function done(id: string, name: string, error = false) {
  return {
    ...tool(id, name),
    tool_result: {
      type: LoadedMessageType.User,
      timestamp: '2026-10-30T10:00:00.000Z',
      message: { role: MessageRole.User, content: [{ type: 'tool_result', tool_use_id: id, content: 'ok', is_error: error }] },
    },
  };
}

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

    // Two calls or more make a card; a lone call is the row itself.
    expect(items.map(item => item.kind)).toEqual(['steps', 'message', 'message']);
    expect(items[0]).toMatchObject({ kind: 'steps', stepCount: 3 });
    expect(items[0].kind === 'steps' && items[0].messages).toEqual([a1, a2]);
    expect(items[1].kind === 'message' && items[1].message).toBe(prose);
    expect(items[2].kind === 'message' && items[2].message).toBe(a3);
  });

  it('never wraps a run of one step in a card', () => {
    const alone = assistant('a1', tool('1'));
    expect(groupStepRuns([alone])).toEqual([{ kind: 'message', message: alone }]);
    // Two calls in one message are two steps: that still earns a card.
    const pair = assistant('a2', tool('1'), tool('2'));
    expect(groupStepRuns([pair])[0].kind).toBe('steps');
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

describe('summarizeStepRun', () => {
  const summary = (...blocks: Array<Record<string, unknown>>) => summarizeStepRun([assistant('a', ...blocks)]);

  it('titles a run by the work its tools actually did', () => {
    expect(summary(done('1', 'Read'), done('2', 'Read'))).toEqual({ kind: 'reading', count: 2, status: 'completed' });
    expect(summary(done('1', 'Grep'), done('2', 'Glob')).kind).toBe('searching');
    expect(summary(done('1', 'Edit'), done('2', 'Write')).kind).toBe('editing');
    expect(summary(done('1', 'Bash'), done('2', 'PowerShell')).kind).toBe('commands');
    expect(summary(done('1', 'Task')).kind).toBe('agentActivity');
    expect(summary(done('1', 'mcp__fs__read')).kind).toBe('agentActivity');
  });

  it('calls a mixed or unknown run agent activity rather than guessing at one', () => {
    expect(summary(done('1', 'Read'), done('2', 'Bash'))).toEqual({ kind: 'agentActivity', count: 2, status: 'completed' });
    expect(summary(done('1', 'SomethingNew')).kind).toBe('agentActivity');
  });

  it('treats reading and listing as one kind of work, and both with searching as exploring', () => {
    expect(summary(done('1', 'Read'), done('2', 'list_files'))).toMatchObject({ kind: 'reading' });
    expect(summary(done('1', 'read_file'), done('2', 'list_files'))).toMatchObject({ kind: 'reading' });
    expect(summary(done('1', 'read_file'), done('2', 'search_files'))).toMatchObject({ kind: 'exploring' });
    expect(summary(done('1', 'list_files'), done('2', 'search_files'))).toMatchObject({ kind: 'exploring' });
    // Exploring and editing are different work: that is still agent activity.
    expect(summary(done('1', 'search_files'), done('2', 'edit_file'))).toMatchObject({ kind: 'agentActivity' });
    expect(mergeStepRunSummaries({ kind: 'reading', count: 1, status: 'completed' },
      { kind: 'searching', count: 1, status: 'completed' })).toEqual({ kind: 'exploring', count: 2, status: 'completed' });
    expect(mergeStepRunSummaries({ kind: 'exploring', count: 1, status: 'completed' },
      { kind: 'reading', count: 1, status: 'completed' }).kind).toBe('exploring');
  });

  it('tells running work, a missing result and an error apart', () => {
    const streaming = { ...assistant('a', tool('1', 'Bash')), isStreaming: true };
    expect(summarizeStepRun([streaming])).toMatchObject({ status: 'running' });
    // A finished reply whose tool never got a result is not an error and is not running.
    expect(summary(tool('1', 'Bash'))).toMatchObject({ status: 'unavailable' });
    expect(summary(done('1', 'Bash', true))).toMatchObject({ status: 'failed' });
    expect(summary({ ...tool('1', 'Bash'), tool_result: {
      type: LoadedMessageType.User,
      message: { role: MessageRole.User, content: [{ type: 'tool_result', content: '​User declined to run this tool.' }] },
    } })).toMatchObject({ status: 'declined' });
  });

  it('reports the worst outcome in a mixed run', () => {
    const mixed = summarizeStepRun([assistant('a', done('1', 'Read'), done('2', 'Bash', true))]);
    expect(mixed).toEqual({ kind: 'agentActivity', count: 2, status: 'failed' });
    expect(mergeStepRunSummaries({ kind: 'reading', count: 1, status: 'running' },
      { kind: 'reading', count: 1, status: 'completed' })).toEqual({ kind: 'reading', count: 2, status: 'running' });
  });

  it('reads each message once, not the growing run', () => {
    const reads: number[] = [];
    const messages = Array.from({ length: 50 }, (_, i) => {
      let count = 0;
      const block = done(`${i}`, 'Read');
      Object.defineProperty(block, 'name', {
        enumerable: true,
        get() { count += 1; return 'Read'; },
      });
      reads.push(-1);
      const message = assistant(`a${i}`, block);
      Object.defineProperty(reads, reads.length - 1, { get: () => count, enumerable: true, configurable: true });
      return message;
    });
    const items = groupStepRuns(messages);
    // isStepOnlyMessage and summarizeStepRun each read the name once per message.
    expect(Array.from(reads)).toEqual(Array.from({ length: 50 }, () => 2));
    expect(items).toHaveLength(1);
    expect(items[0]).toMatchObject({ kind: 'steps', stepCount: 50, summary: { count: 50, status: 'completed' } });
  });

  it('keeps an assistant entry with empty content as an ordinary message, never a zero-step row', () => {
    const empty = assistant('empty');
    expect(isStepOnlyMessage(empty)).toBe(false);
    const items = groupStepRuns([empty]);
    expect(items.map((item) => item.kind)).toEqual(['message']);
    expect(items[0].kind === 'message' && items[0].message).toBe(empty);
  });
});
