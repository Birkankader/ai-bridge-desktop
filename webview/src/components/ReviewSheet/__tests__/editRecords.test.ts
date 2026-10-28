/**
 * Session-changes diffs are rebuilt from what the conversation recorded. The
 * contract that matters is what they refuse to do: invent a previous version.
 */
import { describe, it, expect } from 'vitest';
import type { LoadedMessageDto } from '@/types';
import { collectEditRecords, rebuildEdit, unansweredEditCalls, type EditRecord } from '../editRecords';

const assistant = (...blocks: unknown[]) => ({ type: 'assistant', message: { role: 'assistant', content: blocks } }) as unknown as LoadedMessageDto;
const use = (id: string, name: string, input: Record<string, unknown>) => ({ type: 'tool_use', id, name, input });
const result = (id: string, content: unknown, extra: { is_error?: boolean; written?: unknown } = {}) =>
  ({
    type: 'user',
    message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: id, content, ...(extra.is_error ? { is_error: true } : {}) }] },
    ...(extra.written ? { toolUseResult: extra.written } : {}),
  }) as unknown as LoadedMessageDto;

const DECLINED = '​User declined to run this tool. Asked Claude instead: leave it';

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

  it('says there is nothing to draw for a tool it cannot read', () => {
    expect(rebuildEdit(record('Bash', { command: 'ls' }))).toEqual({ kind: 'unavailable' });
    expect(rebuildEdit(record('Edit', {}))).toEqual({ kind: 'unavailable' });
  });
});
