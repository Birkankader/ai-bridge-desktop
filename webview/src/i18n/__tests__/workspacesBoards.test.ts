import { describe, expect, it } from 'vitest';
import { resources } from './allCatalogs';

/**
 * The Turkish copy of the workspace boards (docs/desktop/design, 2C) is the reference the other
 * languages are translated from. The parity test proves every locale has the keys; this pins the
 * words the boards draw. (Board 2G was the old toolbar's workspace picker, which is gone.)
 */
const tr = resources.tr.workspaces as {
  dialog: Record<string, string>;
  harness: Record<string, string>;
};

describe('Turkish workspace copy matches the boards', () => {
  it('2C names the two project fields "Ana proje" and "Bağlı projeler"', () => {
    expect(tr.dialog.main).toBe('Ana proje');
    expect(tr.dialog.linkedLabel).toBe('Bağlı projeler');
  });
});

describe('every locale says that linked projects are used only with Claude Code', () => {
  it.each(Object.keys(resources))('%s', (locale) => {
    const sentence = (resources[locale].workspaces as { harness: Record<string, string> }).harness.linkedProjectsClaudeOnly;
    expect(sentence).toBeTruthy();
    expect(sentence).toContain('Claude Code');
  });
});
