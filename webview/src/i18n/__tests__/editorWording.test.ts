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

const LOCALES = ['ar', 'de', 'en', 'es', 'fa', 'fr', 'pt', 'ru', 'tr'];

function read(locale: string, namespace: string, path: string[]): unknown {
  return path.reduce<unknown>(
    (node, key) => (node && typeof node === 'object' ? (node as Record<string, unknown>)[key] : undefined),
    resources[locale][namespace],
  );
}

describe('wording that used to name the editor', () => {
  it('knows the nine locales', () => {
    expect(Object.keys(resources).sort()).toEqual(LOCALES);
  });

  it('describes the automatic edit mode as accepting file edits without asking', () => {
    const english = '{{agent}} will make file edits without asking for approval';
    expect(read('en', 'aibridge', ['modes', 'auto_edit', 'description'])).toBe(english);
    // The fallback the mode tag and the mode menu use when a catalog has no entry.
    // It names no agent: the catalog's sentence names the one running the chat.
    expect(INPUT_MODES.auto_edit.description).toBe('Makes file edits without asking for approval');
    // Turkish is translated, like the neighbouring modes; the others keep the English text those
    // locales already use for the mode names and descriptions.
    expect(read('tr', 'aibridge', ['modes', 'auto_edit', 'description'])).toBe(
      '{{agent}} dosya düzenlemelerini onayınızı istemeden yapar.',
    );
    for (const locale of LOCALES) {
      const text = read(locale, 'aibridge', ['modes', 'auto_edit', 'description']);
      expect(typeof text, locale).toBe('string');
      expect(text, locale).not.toMatch(/selected text|seçili metni/);
    }
  });

  it('names the @ file list in the .gitignore setting, in every locale', () => {
    expect(read('en', 'settings', ['general', 'respectGitignore', 'label'])).toBe(
      'Respect .gitignore in the @ file list',
    );
    expect(read('en', 'settings', ['general', 'respectGitignore', 'description'])).toBe(
      'When on, files matching .gitignore patterns are left out of the @ file suggestions.',
    );
    for (const locale of LOCALES) {
      for (const field of ['label', 'description']) {
        const text = read(locale, 'settings', ['general', 'respectGitignore', field]);
        expect(typeof text, `${locale} ${field}`).toBe('string');
        expect(text, `${locale} ${field} names the .gitignore file`).toContain('.gitignore');
        expect(text, `${locale} ${field} names the @ list`).toContain('@');
      }
      // The old label of each locale, which named an editor context, is gone.
      expect(read(locale, 'settings', ['general', 'respectGitignore', 'label']), locale).not.toMatch(
        /editor context|Editor-Kontext|contexto del editor|contexte de l'éditeur|contexto do editor|контекста редактора|Editör bağlamında|زمینه ویرایشگر|سياق المحرر/,
      );
    }
  });
});
