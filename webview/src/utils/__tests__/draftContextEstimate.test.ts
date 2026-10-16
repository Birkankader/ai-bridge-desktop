import { describe, expect, it } from 'vitest';
import { estimateDraftContextTokens } from '../draftContextEstimate';
import { injectIdeContext, type InjectedSelectionKey } from '@/hooks/ideContextTag';
import type { IdeSelectionPayload } from '@/hooks/useIdeSelection';
import { estimateTextTokens } from '@/shared/context-preview';

const file: IdeSelectionPayload = {
  absolutePath: '/project/huge.ts', relativePath: 'huge.ts', workingDir: '/project',
  startLine: null, endLine: null, selectedText: null, isGitignored: false,
};
const selected = { ...file, startLine: 1, endLine: 10000, selectedText: 'large selected code\n'.repeat(10000) };
const base = { content: 'selam', paths: [], selection: null, includeSelection: false };

describe('draft context estimate', () => {
  it('counts only reference paths and draft text for file and folder attachments', () => {
    const paths = ['/project/huge.ts', '/project/folder/'];
    expect(estimateDraftContextTokens({ ...base, paths })).toBe(
      estimateTextTokens('/project/huge.ts\n/project/folder/\n\nselam'),
    );
    expect(estimateDraftContextTokens({ ...base, paths })).toBeLessThan(30);
  });

  it('counts the actual editor path hint instead of an opened file body', () => {
    const actual = injectIdeContext({ ...base, selection: file, includeSelection: true, lastInjected: null });
    const estimate = estimateDraftContextTokens({ ...base, selection: file, includeSelection: true });
    expect(estimate).toBe(estimateTextTokens(actual.content));
    expect(estimate).toBeLessThan(50);
  });

  it('includes explicit selected text while honoring disabled gitignored and slash gates', () => {
    expect(estimateDraftContextTokens({ ...base, selection: selected, includeSelection: true })).toBeGreaterThan(32000);
    expect(estimateDraftContextTokens({ ...base, selection: selected })).toBe(2);
    expect(estimateDraftContextTokens({ ...base, content: '/compact', selection: selected, includeSelection: true })).toBe(2);
    expect(estimateDraftContextTokens({ ...base, selection: { ...selected, isGitignored: true }, includeSelection: true, respectGitignore: true })).toBeLessThan(50);
  });

  it('three consecutive sends inject unchanged selected code only once', () => {
    let lastInjected: InjectedSelectionKey | null = null;
    const outgoing = ['selam', 'ikinci', 'üçüncü'].map(content => {
      const result = injectIdeContext({ content, selection: selected, includeSelection: true, lastInjected });
      if (result.injected) lastInjected = result.injected;
      return result.content;
    });
    expect(outgoing[0]).toContain(selected.selectedText);
    expect(outgoing.slice(1)).toEqual(['ikinci', 'üçüncü']);
    expect(new TextEncoder().encode(outgoing[1]).length).toBe(6);
    expect(new TextEncoder().encode(outgoing[2]).length).toBe(10);
  });
});
