import { describe, expect, it } from 'vitest';
import { i18n } from '@/i18n';
import type { NativeToolProjection } from '@/types';
import { describeNativeToolStep } from '../stepSummary';

const PROJECT = 'C:/work/app';
const syntax = (errors: number, errorsBefore: number) => ({ parser: 'Rust', errors, errorsBefore, at: [], note: 'Syntax check: …' });

function edit(result: Record<string, unknown>, name = 'edit_file'): NativeToolProjection {
  return {
    toolCallId: 'call', name, status: 'done', result,
    arguments: { path: `${PROJECT}/src/lib.rs` },
    preview: { path: `${PROJECT}/src/lib.rs`, before: 'a\n', after: 'b\n' },
  };
}

describe('an edit the syntax check found errors in', () => {
  it('says how many errors the edit added instead of only that it applied', () => {
    const step = describeNativeToolStep({ tool: edit({ path: 'x', writtenBytes: 2, syntax: syntax(3, 1) }), workingDirectory: PROJECT });
    expect(step.result).toEqual({ kind: 'text', key: 'syntaxErrors', values: { count: 2 } });
    expect(i18n.t('step.result.syntaxErrors', { ns: 'chatTools', count: 2 })).toBe('Applied · 2 new syntax errors');
    expect(i18n.t('step.result.syntaxErrors', { ns: 'chatTools', count: 1 })).toBe('Applied · 1 new syntax error');
  });

  it('is an applied edit when the check found nothing new', () => {
    const clean = describeNativeToolStep({ tool: edit({ path: 'x', writtenBytes: 2 }), workingDirectory: PROJECT });
    expect(clean.result.kind).toBe('applied');
    const asBefore = describeNativeToolStep({ tool: edit({ path: 'x', writtenBytes: 2, syntax: syntax(1, 1) }), workingDirectory: PROJECT });
    expect(asBefore.result.kind).toBe('applied');
  });

  it('adds up the files of a patch', () => {
    const patch: NativeToolProjection = {
      toolCallId: 'call', name: 'apply_patch', status: 'done', arguments: {},
      preview: { files: [{ path: `${PROJECT}/a.rs`, before: 'a', after: 'b' }, { path: `${PROJECT}/b.rs`, before: 'a', after: 'b' }] },
      result: { status: 'applied', files: [{ path: 'a', syntax: syntax(2, 0) }, { path: 'b' }, { path: 'c', syntax: syntax(1, 0) }] },
    };
    expect(describeNativeToolStep({ tool: patch, workingDirectory: PROJECT }).result)
      .toEqual({ kind: 'text', key: 'syntaxErrors', values: { count: 3 } });
  });
});
