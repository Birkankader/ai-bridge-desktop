/**
 * The "Loading chat..." placeholder webview/index.html starts #root with, shown
 * from the first paint until React's first render. A windowed JCEF browser has
 * nothing else to show in that time: the IDE cannot draw over it.
 */
import { describe, it, expect, afterEach } from 'vitest';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
// `?raw` rather than node:fs — see ideThemeSync.css.test.ts.
import indexHtml from '../../index.html?raw';
import css from '../index.css?raw';
import { SUPPORTED_LOCALES } from '../i18n/languageMap';

function bootDocument(): Document {
  return new DOMParser().parseFromString(indexHtml, 'text/html');
}

/** The `color: rgb(...)` of the first rule in index.html's inline style whose selector is [selector]. */
function placeholderColor(selector: string): string {
  const style = bootDocument().head.querySelector('style')?.textContent ?? '';
  const escaped = selector.replace(/[.#]/g, (c) => `\\${c}`);
  const rule = new RegExp(`^\\s*${escaped}\\s*\\{[^}]*?color:\\s*rgb\\(([\\d ]+)\\)`, 'm').exec(style);
  if (!rule) throw new Error(`no color rule for ${selector}`);
  return rule[1];
}

/** `--text-secondary-rgb` in the first block of index.css whose selector line is [selector]. */
function textSecondary(selector: string): string {
  const start = css.search(new RegExp(`^${selector.replace(/[.:]/g, (c) => `\\${c}`)}\\s*\\{`, 'm'));
  if (start === -1) throw new Error(`selector not found: ${selector}`);
  const value = /--text-secondary-rgb:\s*([\d ]+);/.exec(css.slice(start));
  if (!value) throw new Error(`no --text-secondary-rgb after ${selector}`);
  return value[1];
}

describe('boot placeholder', () => {
  let root: Root | null = null;

  afterEach(() => {
    act(() => root?.unmount());
    root = null;
    document.body.innerHTML = '';
  });

  it('is what #root holds before the app loads', () => {
    const appRoot = bootDocument().getElementById('root');

    expect(appRoot?.children).toHaveLength(1);
    const placeholder = appRoot?.firstElementChild;
    expect(placeholder?.id).toBe('boot-loading');
    expect(placeholder?.getAttribute('role')).toBe('status');
    expect(placeholder?.textContent).toBe('Loading chat...');
  });

  it('is replaced by the first render, mounted the way main.tsx mounts the app', () => {
    // innerHTML runs no scripts, so this is the page as it stands before the bundle.
    document.body.innerHTML = bootDocument().body.innerHTML;
    const container = document.getElementById('root')!;

    root = createRoot(container);
    act(() => root!.render(<p>app</p>));

    expect(document.getElementById('boot-loading')).toBeNull();
    expect(container.textContent).toBe('app');
  });

  describe('language', () => {
    /** Run the body's inline script, the way the browser does right after #root is parsed. */
    function localizeFor(lang: string): string | null | undefined {
      const boot = bootDocument();
      document.body.innerHTML = boot.body.innerHTML;
      document.documentElement.setAttribute('lang', lang);
      const script = boot.body.querySelector('script:not([src])')?.textContent ?? '';
      new Function(script)();
      return document.getElementById('boot-loading')?.textContent;
    }

    afterEach(() => document.documentElement.setAttribute('lang', 'en'));

    it('stays English for en and for a lang it has no text for', () => {
      expect(localizeFor('en')).toBe('Loading chat...');
      expect(localizeFor('ko')).toBe('Loading chat...');
    });

    it('has its own text for every other UI locale', () => {
      const texts = SUPPORTED_LOCALES.filter((locale) => locale !== 'en').map(localizeFor);

      expect(texts).not.toContain('Loading chat...');
      expect(new Set(texts).size).toBe(texts.length);
      expect(localizeFor('tr')).toBe('Sohbet yükleniyor...');
    });
  });

  it('is colored like secondary text, light and dark', () => {
    expect(placeholderColor('#boot-loading')).toBe(textSecondary(':root'));
    expect(placeholderColor('.dark #boot-loading')).toBe(textSecondary('.dark'));
  });
});
