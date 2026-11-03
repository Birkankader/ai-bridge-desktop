import { describe, expect, it } from 'vitest';
import type { EngineEvent, EngineEventEnvelope } from '@/shared';
import type { LoadedMessageDto } from '@/types';
import { hasCommandCalls } from '../sessionChanges';
import { computeTurnChanges } from '../turnChanges';
import { filesBeyondConversation } from '../workingTreeChanges';

let seq = 0;
const frame = (runId: string, event: EngineEvent): EngineEventEnvelope => ({
  schemaVersion: 1, runtimeId: 'native', sessionId: 's', runId, seq: ++seq, timestamp: '2026-11-02T00:00:00Z', event,
});

const edit = (runId: string, id: string, path: string, before: string, after: string) => [
  frame(runId, { type: 'tool_call', toolCallId: id, name: 'edit_file', arguments: { path } }),
  frame(runId, { type: 'tool_intent', toolCallId: id, name: 'edit_file', preview: { path, before, after } } as unknown as EngineEvent),
  frame(runId, { type: 'tool_result', toolCallId: id, name: 'edit_file', content: 'ok', isError: false, outcome: 'completed' }),
];

const journal = (nativeEvents: EngineEventEnvelope[]): LoadedMessageDto =>
  ({ type: 'system', uuid: 'journal', runtimeId: 'native', nativeEvents }) as unknown as LoadedMessageDto;

describe('computeTurnChanges, built-in agent', () => {
  const events = [
    frame('run-1', { type: 'turn_started', messageId: 'm1', content: 'fix the cart' }),
    ...edit('run-1', 'c1', '/p/cart.ts', 'a\n', 'b\n'),
    frame('run-1', { type: 'turn_ended', status: 'completed' }),
    frame('run-2', { type: 'turn_started', messageId: 'm2', content: 'just asking' }),
    frame('run-2', { type: 'turn_ended', status: 'completed' }),
    frame('run-3', { type: 'turn_started', messageId: 'm3', content: 'tests and prices' }),
    frame('run-3', { type: 'tool_call', toolCallId: 'c2', name: 'run_command', arguments: { command: 'npm test' } }),
    ...edit('run-3', 'c3', '/p/cart.ts', 'b\n', 'c\n'),
    ...edit('run-3', 'c4', '/p/prices.ts', '', 'x\n'),
    frame('run-3', { type: 'turn_ended', status: 'completed' }),
  ];

  it('gives each run its own files, numbered among all the turns', () => {
    const turns = computeTurnChanges([journal(events)], { settled: true });

    expect(turns.map((turn) => [turn.number, turn.runId, turn.label])).toEqual([
      [1, 'run-1', 'fix the cart'],
      [2, 'run-2', 'just asking'],
      [3, 'run-3', 'tests and prices'],
    ]);
    expect(turns[0].files.map((file) => file.path)).toEqual(['/p/cart.ts']);
    expect(turns[1].files).toEqual([]);
    expect(turns[2].files.map((file) => file.path)).toEqual(['/p/cart.ts', '/p/prices.ts']);
  });

  it('counts a file edited in two turns only for what each did', () => {
    const turns = computeTurnChanges([journal(events)], { settled: true });

    expect(turns[0].files[0]).toMatchObject({ added: 1, removed: 1, toolUseIds: ['c1'] });
    expect(turns[2].files[0]).toMatchObject({ added: 1, removed: 1, toolUseIds: ['c3'] });
  });

  it('lists the commands, whose effects are in no file of the turn', () => {
    const turns = computeTurnChanges([journal(events)], { settled: true });

    expect(turns[2].commands).toEqual(['npm test']);
    expect(turns[0].commands).toEqual([]);
  });

  it('skips a run that started no turn', () => {
    const turns = computeTurnChanges([journal([frame('apply', { type: 'native_apply', applyId: 'a', kind: 'file_revert', files: [] })])]);

    expect(turns).toEqual([]);
  });
});

describe('computeTurnChanges, external agent', () => {
  const send = (uuid: string, text: string) =>
    ({ type: 'user', uuid, message: { role: 'user', content: text } }) as unknown as LoadedMessageDto;
  const tool = (uuid: string, name: string, input: Record<string, unknown>, id: string) =>
    ({ type: 'assistant', uuid, message: { role: 'assistant', content: [{ type: 'tool_use', id, name, input }] } }) as unknown as LoadedMessageDto;
  const result = (uuid: string, id: string) =>
    ({ type: 'user', uuid, message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: id, content: 'ok' }] } }) as unknown as LoadedMessageDto;

  it('runs a turn from one send to the next, a tool result not being a send', () => {
    const turns = computeTurnChanges([
      send('u1', 'first'),
      tool('a1', 'Write', { file_path: '/p/a.ts', content: 'x\n' }, 't1'),
      result('r1', 't1'),
      tool('a2', 'Bash', { command: 'ls' }, 't2'),
      result('r2', 't2'),
      send('u2', 'second'),
      tool('a3', 'Write', { file_path: '/p/b.ts', content: 'y\n' }, 't3'),
      result('r3', 't3'),
    ], { settled: true });

    expect(turns.map((turn) => [turn.number, turn.label, turn.files.map((file) => file.path), turn.commands])).toEqual([
      [1, 'first', ['/p/a.ts'], ['ls']],
      [2, 'second', ['/p/b.ts'], []],
    ]);
  });

  it('notices a command, of either kind of agent', () => {
    expect(hasCommandCalls([tool('a', 'Bash', { command: 'ls' }, 't')])).toBe(true);
    expect(hasCommandCalls([tool('a', 'Write', { file_path: 'x' }, 't')])).toBe(false);
    expect(hasCommandCalls([journal([frame('r', { type: 'tool_call', toolCallId: 'c', name: 'run_command', arguments: {} })])])).toBe(true);
  });
});

describe('filesBeyondConversation', () => {
  const file = (path: string) => ({ path, origPath: null, index: '.', worktree: 'M', kind: 'changed' as const });
  const change = (path: string, status: 'applied' | 'rejected' = 'applied') => ({ path, added: 1, removed: 0, toolUseIds: ['x'], status });

  it('leaves out what the conversation edited, whatever the case or the slashes', () => {
    const left = filesBeyondConversation(
      [file('src/a.ts'), file('dist/out.js')],
      'D:/Work/repo',
      [change('d:\\work\\repo\\src\\a.ts')],
      'D:/Work/repo',
    );

    expect(left.map((entry) => entry.path)).toEqual(['dist/out.js']);
  });

  it('resolves a relative path against the working directory', () => {
    const left = filesBeyondConversation([file('a.ts')], '/repo', [change('a.ts')], '/repo');

    expect(left).toEqual([]);
  });

  it('keeps a file whose edit was declined: git says it differs for another reason', () => {
    const left = filesBeyondConversation([file('a.ts')], '/repo', [change('/repo/a.ts', 'rejected')], '/repo');

    expect(left.map((entry) => entry.path)).toEqual(['a.ts']);
  });
});
