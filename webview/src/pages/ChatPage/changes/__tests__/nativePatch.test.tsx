import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { EngineEvent } from '@/shared';
import type { LoadedMessageDto, NativeToolProjection } from '@/types';
import { collectEditRecords, rebuildEdit } from '@/components/ReviewSheet/editRecords';
import { computeSessionChanges } from '../sessionChanges';
import { summarizeStepRun } from '../../groupStepRuns';
import { describeNativeToolStep } from '../../message-renderers/stepSummary';
import { NativePermissionPreview } from '../../PermissionBanner/NativePermissionPreview';

const edits = [
  { path: 'a.ts', old_string: 'one', new_string: 'two' },
  { path: 'b.ts', old_string: 'three', new_string: 'four' },
  { path: 'c.ts', content: 'new\n' },
];
const preview = {
  tool: 'apply_patch',
  files: [
    { tool: 'edit_file', path: 'D:/repo/a.ts', before: 'one\n', after: 'two\n', createsFile: false },
    { tool: 'edit_file', path: 'D:/repo/b.ts', before: 'three\n', after: 'four\n', createsFile: false },
    { tool: 'write_file', path: 'D:/repo/c.ts', before: '', after: 'new\n', createsFile: true },
  ],
};

function journal(result: Partial<Extract<EngineEvent, { type: 'tool_result' }>>, declined = false): LoadedMessageDto[] {
  const events = [
    { type: 'tool_call', toolCallId: 'p1', name: 'apply_patch', arguments: { edits } },
    { type: 'permission_requested', requestId: 'r1', toolCallId: 'p1', name: 'apply_patch', arguments: { edits }, preview },
    ...(declined ? [{ type: 'permission_resolved', requestId: 'r1', toolCallId: 'p1', approved: false }] : []),
    { type: 'tool_result', toolCallId: 'p1', name: 'apply_patch', content: {}, isError: false, outcome: 'completed', ...result },
  ];
  return [{
    type: 'system',
    uuid: 'native-journal:native-session',
    runtimeId: 'native',
    nativeEvents: events.map((event, index) => ({
      schemaVersion: 1, runtimeId: 'native', sessionId: 'native-session', runId: 'run', seq: index + 1,
      timestamp: '2026-11-02T00:00:00.000Z', event,
    })),
  } as unknown as LoadedMessageDto];
}

describe('one patch over several files', () => {
  it('is one row per file in the changes, each with its own diff and id', () => {
    const changes = computeSessionChanges(journal({}));
    expect(changes.map(change => [change.path, change.status, change.added, change.removed, change.toolUseIds])).toEqual([
      ['D:/repo/a.ts', 'applied', 1, 1, ['p1#0']],
      ['D:/repo/b.ts', 'applied', 1, 1, ['p1#1']],
      ['D:/repo/c.ts', 'applied', 1, 0, ['p1#2']],
    ]);
  });

  it('counts only what a write that stopped midway really wrote', () => {
    const changes = computeSessionChanges(journal({
      isError: true, outcome: 'terminated',
      content: { error: 'stopped at b.ts', written: ['D:/repo/a.ts'], notWritten: ['D:/repo/b.ts', 'D:/repo/c.ts'], inspectionRequired: true },
    }));
    expect(changes.map(change => [change.path, change.status])).toEqual([
      ['D:/repo/a.ts', 'applied'],
      ['D:/repo/b.ts', 'rejected'],
      ['D:/repo/c.ts', 'rejected'],
    ]);
    const records = collectEditRecords(journal({
      isError: true, outcome: 'terminated',
      content: { written: ['D:/repo/a.ts'], notWritten: ['D:/repo/b.ts', 'D:/repo/c.ts'] },
    }), ['p1#0', 'p1#1']);
    expect(records.get('p1#0')?.status).toBe('applied');
    expect(records.get('p1#1')?.status).toBe('failed');
  });

  it('reads in the review sheet as the single edits it holds', () => {
    const records = collectEditRecords(journal({}), ['p1#0', 'p1#2']);
    expect(records.get('p1#0')).toMatchObject({ tool: 'edit_file', status: 'applied' });
    expect(rebuildEdit(records.get('p1#0')!)).toMatchObject({ kind: 'cards', newFile: false });
    expect(rebuildEdit(records.get('p1#2')!)).toMatchObject({ kind: 'cards', newFile: true });
    expect(records.has('p1')).toBe(false);
  });

  it('is rejected as a whole when declined', () => {
    expect(computeSessionChanges(journal({ isError: true, outcome: 'not_started' }, true)).every(change => change.status === 'rejected')).toBe(true);
    const records = collectEditRecords(journal({ isError: true, outcome: 'not_started' }, true), ['p1#1']);
    expect(records.get('p1#1')?.status).toBe('declined');
  });

  it('names its files and totals on its step line and counts each file in the run', () => {
    const tool = { toolCallId: 'p1', name: 'apply_patch', arguments: { edits }, status: 'done', preview } as NativeToolProjection;
    const step = describeNativeToolStep({ tool, workingDirectory: 'D:/repo' });
    expect(step).toMatchObject({ sentence: 'edit', target: 'a.ts, b.ts, c.ts' });
    expect(step.stat).toEqual({ added: 3, removed: 2 });
    const summary = summarizeStepRun([{ nativeTool: tool } as LoadedMessageDto]);
    expect(summary.edited.size).toBe(3);
  });

  it('shows every file and its diff on the one card', () => {
    render(<NativePermissionPreview preview={preview} />);
    expect(screen.getByText('D:/repo/a.ts')).toBeVisible();
    expect(screen.getByText('D:/repo/b.ts')).toBeVisible();
    expect(screen.getByText('D:/repo/c.ts')).toBeVisible();
    expect(screen.getAllByText(/four/).length).toBeGreaterThan(0);
  });
});
