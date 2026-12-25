import { describe, expect, it } from 'vitest';
import { INPUT_MODES } from '@/types/chatInput';
import { resources } from './allCatalogs';

/**
 * Two strings used to describe the editor of the JetBrains plugin, which the desktop app does not
 * have: the "Edit automatically" mode ("your selected text or the whole file") and the .gitignore
 * setting ("editor context"). They now say what the CLI does: a mode that accepts file edits without
 * asking, and the `@` file list. Every locale is pinned, because a locale that keeps the old text
 * still reads as if there were an editor selection.
 */

const LOCALES = ['en', 'tr'];

function read(locale: string, namespace: string, path: string[]): unknown {
  return path.reduce<unknown>(
    (node, key) => (node && typeof node === 'object' ? (node as Record<string, unknown>)[key] : undefined),
    resources[locale][namespace],
  );
}

describe('wording that used to name the editor', () => {
  it('knows the two locales', () => {
    expect(Object.keys(resources).sort()).toEqual(LOCALES);
  });

  it('describes the automatic edit mode as accepting file edits without asking', () => {
    const english = '{{agent}} will make file edits without asking for approval';
    expect(read('en', 'aibridge', ['modes', 'auto_edit', 'description'])).toBe(english);
    // The fallback the mode tag and the mode menu use when a catalog has no entry.
    // It names no agent: the catalog's sentence names the one running the chat.
    expect(INPUT_MODES.auto_edit.description).toBe('Makes file edits without asking for approval');
    // Turkish is translated, like the neighbouring modes.
    expect(read('tr', 'aibridge', ['modes', 'auto_edit', 'description'])).toBe(
      '{{agent}} dosya düzenlemelerini onayınızı istemeden yapar.',
    );
    for (const locale of LOCALES) {
      const text = read(locale, 'aibridge', ['modes', 'auto_edit', 'description']);
      expect(typeof text, locale).toBe('string');
      expect(text, locale).not.toMatch(/selected text|seçili metni/);
    }
  });

  // The app reads this key of Claude Code's nowhere: its own list is Git's (files/index.rs). A label
  // that said "the @ file list" sent people here to change a list the switch does not touch.
  it('says whose @ list the .gitignore setting changes, in every locale', () => {
    expect(read('en', 'settings', ['general', 'respectGitignore', 'label'])).toBe(
      "Respect .gitignore in Claude Code's @ list",
    );
    expect(read('en', 'settings', ['general', 'respectGitignore', 'description'])).toBe(
      "For the @ list of Claude Code in the terminal. AI Bridge's own @ list always follows .gitignore in a Git project.",
    );
    for (const locale of LOCALES) {
      for (const field of ['label', 'description']) {
        const text = read(locale, 'settings', ['general', 'respectGitignore', field]);
        expect(typeof text, `${locale} ${field}`).toBe('string');
        expect(text, `${locale} ${field} names the .gitignore file`).toContain('.gitignore');
        expect(text, `${locale} ${field} names the @ list`).toContain('@');
        expect(text, `${locale} ${field} says whose list`).toContain('Claude Code');
      }
      // The old label of each locale, which named an editor context, is gone.
      expect(read(locale, 'settings', ['general', 'respectGitignore', 'label']), locale).not.toMatch(
        /editor context|Editör bağlamında/,
      );
    }
  });
});
