/**
 * Session-changes diffs are rebuilt from what the conversation recorded. The
 * contract that matters is what they refuse to do: invent a previous version.
 */
import { describe, it, expect } from 'vitest';
import type { LoadedMessageDto } from '@/types';
import type { EngineEvent, EngineEventEnvelope } from '@/shared';
import { aggregateEditChain, collectEditRecords, rebuildEdit, unansweredEditCalls, type EditRecord } from '../editRecords';

const assistant = (...blocks: unknown[]) => ({ type: 'assistant', message: { role: 'assistant', content: blocks } }) as unknown as LoadedMessageDto;
const use = (id: string, name: string, input: Record<string, unknown>) => ({ type: 'tool_use', id, name, input });
const result = (id: string, content: unknown, extra: { is_error?: boolean; written?: unknown } = {}) =>
  ({
    type: 'user',
    message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: id, content, ...(extra.is_error ? { is_error: true } : {}) }] },
    ...(extra.written ? { toolUseResult: extra.written } : {}),
  }) as unknown as LoadedMessageDto;

const DECLINED = '​User declined to run this tool. Asked Claude instead: leave it';

const frame = (seq: number, event: EngineEvent): EngineEventEnvelope => ({
  schemaVersion: 1, runtimeId: 'native', sessionId: 'native-session', runId: 'run', seq,
  timestamp: '2026-10-30T00:00:00.000Z', event,
});
const nativeJournal = (events: EngineEventEnvelope[]) => ({
  type: 'system', uuid: 'native-journal:native-session', runtimeId: 'native', nativeEvents: events,
}) as unknown as LoadedMessageDto;

describe('collectEditRecords', () => {
  const messages = [
    assistant(use('t1', 'Edit', { file_path: '/p/a.ts', old_string: 'a', new_string: 'b' })),
    result('t1', 'ok', { written: { structuredPatch: [] } }),
    assistant(use('t2', 'Edit', { file_path: '/p/a.ts' })),
    result('t2', DECLINED, { is_error: true }),
    assistant(use('t3', 'Write', { file_path: '/p/b.ts', content: 'x' })),
    result('t3', 'boom', { is_error: true }),
    assistant(use('t4', 'Edit', { file_path: '/p/c.ts' })),
    assistant(use('other', 'Bash', { command: 'ls' })),
  ];

  it('finds the calls it was asked for, with what became of each', () => {
    const records = collectEditRecords(messages, ['t1', 't2', 't3', 't4']);

    expect([...records.values()].map((r) => [r.toolUseId, r.tool, r.status])).toEqual([
      ['t1', 'Edit', 'applied'],
      ['t2', 'Edit', 'declined'],
      ['t3', 'Write', 'failed'],
      ['t4', 'Edit', 'pending'],
    ]);
  });

  it('keeps the call input and the CLI record of the write', () => {
    const records = collectEditRecords(messages, ['t1']);

    expect(records.get('t1')?.input).toMatchObject({ old_string: 'a', new_string: 'b' });
    expect(records.get('t1')?.written).toEqual({ structuredPatch: [] });
  });

  it('leaves out a call that is not loaded', () => {
    expect(collectEditRecords(messages, ['missing']).size).toBe(0);
  });

  it('reads a result whose content is a list of blocks', () => {
    const records = collectEditRecords(
      [
        assistant(use('t9', 'Edit', {})),
        result('t9', [{ type: 'text', text: DECLINED }], { is_error: true }),
      ],
      ['t9'],
    );

    expect(records.get('t9')?.status).toBe('declined');
  });

  it('reads a native intent and result instead of a Claude tool_use block', () => {
    const records = collectEditRecords([
      nativeJournal([
        frame(1, { type: 'tool_intent', toolCallId: 'n1', name: 'edit_file',
          arguments: { path: '/p/a.ts', old_string: 'a', new_string: 'b' },
          preview: { tool: 'edit_file', path: '/p/a.ts', before: 'a\n', after: 'b\n', createsFile: false } }),
        frame(2, { type: 'tool_result', toolCallId: 'n1', name: 'edit_file',
          content: { path: '/p/a.ts' }, isError: false, outcome: 'completed' }),
      ]),
    ], ['n1']);
    expect(records.get('n1')).toMatchObject({
      tool: 'edit_file', status: 'applied',
      written: { type: 'update', originalFile: 'a\n', content: 'b\n' },
    });
  });

  it('keeps a declined native edit, with the diff its approval preview showed', () => {
    const records = collectEditRecords([
      nativeJournal([
        frame(1, { type: 'tool_call', toolCallId: 'n2', name: 'edit_file',
          arguments: { path: 'src/a.ts', old_string: 'b', new_string: 'B' } }),
        frame(2, { type: 'permission_requested', requestId: 'p', toolCallId: 'n2', name: 'edit_file',
          arguments: { path: 'src/a.ts', old_string: 'b', new_string: 'B' },
          preview: { tool: 'edit_file', path: 'D:/repo/src/a.ts', before: 'a\nb\n', after: 'a\nB\n', createsFile: false } }),
        frame(3, { type: 'permission_resolved', requestId: 'p', toolCallId: 'n2', approved: false }),
        frame(4, { type: 'tool_result', toolCallId: 'n2', name: 'edit_file',
          content: { error: 'The user declined this tool action.' }, isError: true }),
      ]),
    ], ['n2']);
    const record = records.get('n2');
    expect(record).toMatchObject({ tool: 'edit_file', status: 'declined' });
    expect(rebuildEdit(record!)).toMatchObject({ kind: 'cards', numbered: true, newFile: false });
  });

  it('keeps a native call that failed before its intent, with an honest fallback', () => {
    const records = collectEditRecords([
      nativeJournal([
        frame(1, { type: 'tool_call', toolCallId: 'n3', name: 'edit_file',
          arguments: { path: 'a.ts', old_string: 'one', new_string: 'two' } }),
        frame(2, { type: 'tool_result', toolCallId: 'n3', name: 'edit_file',
          content: { error: 'old_string must match exactly once; no edit was prepared' },
          isError: true, outcome: 'not_started' }),
      ]),
    ], ['n3']);
    expect(records.get('n3')).toMatchObject({ status: 'failed' });
    expect(records.get('n3')?.written).toBeUndefined();
    // No preview was recorded: the call's own strings are drawn, without line numbers.
    expect(rebuildEdit(records.get('n3')!)).toMatchObject({ kind: 'cards', numbered: false });
  });

  it('lets the durable intent preview replace the approval preview', () => {
    const records = collectEditRecords([
      nativeJournal([
        frame(1, { type: 'permission_requested', requestId: 'p', toolCallId: 'n4', name: 'edit_file',
          arguments: { path: 'a.ts', old_string: 'b', new_string: 'B' },
          preview: { tool: 'edit_file', path: '/p/a.ts', before: 'b\n', after: 'B\n', createsFile: false } }),
        frame(2, { type: 'tool_intent', toolCallId: 'n4', name: 'edit_file',
          arguments: { path: 'a.ts', old_string: 'b', new_string: 'B' },
          preview: { tool: 'edit_file', path: '/p/a.ts', before: 'a\nb\n', after: 'a\nB\n', createsFile: false } }),
        frame(3, { type: 'tool_result', toolCallId: 'n4', name: 'edit_file',
          content: { path: '/p/a.ts' }, isError: false, outcome: 'completed' }),
      ]),
    ], ['n4']);
    expect(records.get('n4')?.written).toEqual({
      type: 'update', originalFile: 'a\nb\n', content: 'a\nB\n',
    });
  });
});

describe('unansweredEditCalls', () => {
  it('lists edit calls with no result yet, in conversation order', () => {
    const messages = [
      assistant(use('a', 'Edit', {})),
      assistant(use('b', 'Bash', {})),
      result('a', 'ok'),
      assistant(use('c', 'Write', {})),
      assistant(use('d', 'MultiEdit', {})),
    ];

    expect(unansweredEditCalls(messages)).toEqual(['c', 'd']);
  });
});

describe('rebuildEdit', () => {
  const record = (tool: string, input: Record<string, unknown>, written?: Record<string, unknown>): EditRecord => ({
    toolUseId: 'x',
    tool,
    input,
    status: 'applied',
    written,
  });

  it('prefers the CLI record, which reflects a partial approval or a correction', () => {
    const rebuilt = rebuildEdit(
      record(
        'Edit',
        { old_string: 'a', new_string: 'b' },
        { structuredPatch: [{ oldStart: 5, oldLines: 1, newStart: 5, newLines: 1, lines: ['-written', '+instead'] }] },
      ),
    );

    expect(rebuilt).toMatchObject({ kind: 'cards', numbered: true });
    if (rebuilt.kind === 'cards') expect(rebuilt.cards[0].rows.map((r) => r.text)).toEqual(['written', 'instead']);
  });

  it('falls back to the two strings of an Edit, without line numbers', () => {
    const rebuilt = rebuildEdit(record('Edit', { old_string: 'const a = 1;', new_string: 'const a = 2;' }));

    expect(rebuilt).toMatchObject({ kind: 'cards', numbered: false });
    if (rebuilt.kind === 'cards') expect(rebuilt.cards[0].rows.every((r) => r.oldNo === null && r.newNo === null)).toBe(true);
  });

  it('joins the edits of a MultiEdit, numbering the cards across them', () => {
    const rebuilt = rebuildEdit(
      record('MultiEdit', {
        edits: [
          { old_string: 'a', new_string: 'b' },
          { old_string: 'c', new_string: 'd' },
        ],
      }),
    );

    expect(rebuilt.kind).toBe('cards');
    if (rebuilt.kind === 'cards') expect(rebuilt.cards.map((c) => c.block.index)).toEqual([0, 1]);
  });

  it('draws a Write that created the file as additions', () => {
    const rebuilt = rebuildEdit(record('Write', { content: 'a\nb\n' }, { type: 'create', structuredPatch: [] }));

    expect(rebuilt).toMatchObject({ kind: 'cards', numbered: true, newFile: true });
    if (rebuilt.kind === 'cards') expect(rebuilt.cards[0].rows.every((r) => r.kind === 'add')).toBe(true);
  });

  it('diffs a Write against the previous file when the record carries it', () => {
    const rebuilt = rebuildEdit(record('Write', { content: 'a\nB\n' }, { type: 'update', originalFile: 'a\nb\n', structuredPatch: [] }));

    expect(rebuilt).toMatchObject({ kind: 'cards', numbered: true, newFile: false });
  });

  // The case the sheet must not paper over.
  it('does not invent a diff for a Write over a file it knows nothing about', () => {
    const rebuilt = rebuildEdit(record('Write', { content: 'hello\nworld\n' }));

    expect(rebuilt).toEqual({ kind: 'plain', lines: ['hello', 'world'], reason: 'write-unknown-previous' });
  });

  it('shows a notebook cell as plain source: the cell it replaced was not recorded', () => {
    expect(rebuildEdit(record('NotebookEdit', { new_source: 'print(1)' }))).toEqual({
      kind: 'plain',
      lines: ['print(1)'],
      reason: 'notebook-cell',
    });
  });

  it('diffs a native edit from the intent preview', () => {
    const rebuilt = rebuildEdit(record('edit_file', { path: '/p/a.ts' }, {
      type: 'update', originalFile: 'a\nb\n', content: 'a\nc\n',
    }));

    expect(rebuilt).toMatchObject({ kind: 'cards', numbered: true, newFile: false });
  });

  it('says there is nothing to draw for a tool it cannot read', () => {
    expect(rebuildEdit(record('Bash', { command: 'ls' }))).toEqual({ kind: 'unavailable' });
    expect(rebuildEdit(record('Edit', {}))).toEqual({ kind: 'unavailable' });
  });
});

describe('aggregateEditChain', () => {
  const applied = (id: string, before: string | null, after: string): EditRecord => ({
    toolUseId: id,
    tool: 'Write',
    input: {},
    status: 'applied',
    written: before === null
      ? { type: 'create', content: after }
      : { type: 'update', originalFile: before, content: after },
  });

  it('nets a continuous chain of applied full-file writes', () => {
    expect(aggregateEditChain([applied('a', 'one', 'two'), applied('b', 'two', 'three')]))
      .toEqual({ kind: 'net', before: 'one', after: 'three', edits: 2 });
  });

  it('ends the net at the text a recorded revert left', () => {
    expect(aggregateEditChain([applied('a', 'one', 'two')], undefined, 'one'))
      .toEqual({ kind: 'net', before: 'one', after: 'one', edits: 1 });
    // A whole-file revert of a created file removes it; null is the empty text.
    expect(aggregateEditChain([applied('a', null, 'one')], undefined, null))
      .toEqual({ kind: 'net', before: '', after: '', edits: 1 });
  });

  it('starts a created file from empty, and keeps the last recorded after', () => {
    expect(aggregateEditChain([applied('a', null, 'one'), applied('b', 'one', 'two')]))
      .toEqual({ kind: 'net', before: '', after: 'two', edits: 2 });
  });

  it('refuses a gap: the next before is not the previous after', () => {
    expect(aggregateEditChain([applied('a', 'one', 'two'), applied('b', 'somewhere else', 'three')]))
      .toEqual({ kind: 'unavailable', reason: 'gap' });
  });

  it('refuses when an edit was declined, failed or is waiting', () => {
    const declined = { ...applied('b', 'two', 'three'), status: 'declined' as const };
    expect(aggregateEditChain([applied('a', 'one', 'two'), declined]))
      .toEqual({ kind: 'unavailable', reason: 'not-applied' });
  });

  it('refuses when an edit only recorded a patch, not the full text', () => {
    const partial = { ...applied('b', 'two', 'three'), written: { structuredPatch: [] } };
    expect(aggregateEditChain([applied('a', 'one', 'two'), partial]))
      .toEqual({ kind: 'unavailable', reason: 'incomplete' });
  });

  it('shows the net view for one applied full-text edit, and nothing for no records', () => {
    expect(aggregateEditChain([applied('a', 'one', 'two')]))
      .toEqual({ kind: 'net', before: 'one', after: 'two', edits: 1 });
    expect(aggregateEditChain([])).toEqual({ kind: 'unavailable', reason: 'none' });
  });

  it('refuses when a call of the file is not loaded, even if the loaded pair fits', () => {
    expect(aggregateEditChain([applied('a', 'one', 'two'), applied('b', 'two', 'three')], ['a', 'missing', 'b']))
      .toEqual({ kind: 'unavailable', reason: 'missing' });
    expect(aggregateEditChain([applied('a', 'one', 'two')], ['a', 'b']))
      .toEqual({ kind: 'unavailable', reason: 'missing' });
  });
});
