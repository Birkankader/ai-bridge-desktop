import { MODERN_TECHNICAL_SYNTAX } from '@/theme/modernTechnicalSyntax';
import { createHighlighter, bundledLanguages, type Highlighter } from 'shiki';
import type { BundledLanguage, BundledTheme } from 'shiki';
import type { CodeHighlighterPlugin, HighlightOptions } from 'streamdown';

// Streamdown exports the plugin interface but not its result type, so derive it
// from the interface rather than restating the shape and risking drift.
type HighlightResult = NonNullable<ReturnType<CodeHighlighterPlugin['highlight']>>;

// Streamdown ships no highlighter of its own: `<Streamdown shikiTheme={...}>`
// only names the themes, and the code block falls back to one span per line
// with `color: inherit` unless `plugins.code` supplies an actual highlighter
// (issue #282). This module is that highlighter.
//
// Shiki loads grammars as local chunks on demand. Keep its alias registry rather
// than maintaining an incomplete language list in the renderer.
const THEMES: [BundledTheme, BundledTheme] = ['github-light', 'github-dark'];
// Tokenization is synchronous. Bound both source length and pathological long
// lines; larger blocks retain every byte and Copy/Wrap through plain rendering.
export const MAX_HIGHLIGHT_CHARACTERS = 16 * 1024;
export const MAX_HIGHLIGHT_LINE_CHARACTERS = 2 * 1024;

function withinHighlightBudget(source: string): boolean {
    if (source.length > MAX_HIGHLIGHT_CHARACTERS) return false;
    let lineStart = 0;
    for (let index = 0; index <= source.length; index++) {
        if (index - lineStart > MAX_HIGHLIGHT_LINE_CHARACTERS) return false;
        if (source.charCodeAt(index) === 10) lineStart = index + 1;
    }
    return true;
}

let highlighter: Highlighter | null = null;
let highlighterPromise: Promise<Highlighter> | null = null;

// Shiki resolves aliases (`ts` → typescript) through this map, so membership
// here is the same question as "will Shiki accept this fence?".
const isSupported = (language: string): language is BundledLanguage =>
    Object.prototype.hasOwnProperty.call(bundledLanguages, language);

const loadHighlighter = (): Promise<Highlighter> => {
    highlighterPromise ??= createHighlighter({
        themes: [...THEMES, MODERN_TECHNICAL_SYNTAX],
        // Grammars are loaded per language on first use; preloading all of them
        // would parse every grammar in the bundle at startup.
        langs: [],
    }).then((created) => {
        highlighter = created;
        return created;
    });
    return highlighterPromise;
};

const languagePromises = new Map<string, Promise<void>>();

const loadLanguage = (language: BundledLanguage): Promise<void> => {
    let pending = languagePromises.get(language);
    if (!pending) {
        pending = loadHighlighter().then((core) => core.loadLanguage(language));
        languagePromises.set(language, pending);
    }
    return pending;
};

const tokenize = (core: Highlighter, options: HighlightOptions): HighlightResult => {
    const result = core.codeToTokens(options.code, {
        lang: options.language,
        themes: { light: THEMES[0], dark: THEMES[1], modern: 'ai-bridge-modern-technical' },
    });
    return { tokens: result.tokens, fg: result.fg, bg: result.bg };
};

export const code: CodeHighlighterPlugin = {
    name: 'shiki',
    type: 'code-highlighter',

    // Synchronous once the grammar is loaded — the common case after a session
    // has rendered one block of a language, and what keeps re-renders during
    // streaming from flashing back to uncoloured text. Otherwise return null
    // and resolve through the callback, the contract Streamdown documents for
    // async highlighters.
    highlight: (options, callback) => {
        const language = options.language as string;
        if (!withinHighlightBudget(options.code) || !isSupported(language)) {
            return null;
        }

        if (highlighter?.getLoadedLanguages().includes(language)) {
            return tokenize(highlighter, options);
        }

        if (callback) {
            void loadLanguage(language)
                .then(() => {
                    if (highlighter) {
                        callback(tokenize(highlighter, options));
                    }
                })
                // A grammar that fails to load must not take the chat down with
                // it: the block simply stays on Streamdown's uncoloured
                // fallback, which is how every block looked before this plugin.
                .catch(() => undefined);
        }

        return null;
    },

    supportsLanguage: (language) => isSupported(language as string),

    getSupportedLanguages: () => Object.keys(bundledLanguages) as BundledLanguage[],

    getThemes: () => THEMES,
};

/** No grammar work for a growing fence; completed bounded blocks color once. */
export const streamingCode: CodeHighlighterPlugin = { ...code, highlight: () => null };

/**
 * One file for the read-only viewer: Shiki's HTML, or null when the language is
 * unknown or the file is over the budget (the viewer then shows plain text).
 *
 * Its own budget is separate from the streaming one: a file the user opened is
 * static, so it may be larger than a code block that grows token by token.
 */
export const MAX_VIEWER_HIGHLIGHT_CHARACTERS = 200 * 1024;

export async function highlightSource(
  source: string,
  language: string,
  dark: boolean,
): Promise<string | null> {
  if (source.length > MAX_VIEWER_HIGHLIGHT_CHARACTERS || !isSupported(language)) return null;
  try {
    const core = await loadHighlighter();
    await loadLanguage(language);
    const html = core.codeToHtml(source, {
      lang: language,
      theme: dark ? THEMES[1] : THEMES[0],
    });
    // Shiki separates its block line elements with a newline, and the surrounding
    // `<pre>` preserves it: each block already breaks the line, so that newline drew a
    // blank line after every one. Drop only those separators. A trailing newline in the
    // file is Shiki's own empty last line element and stays (editors show it too), and
    // CRLF is normalised away by the tokenizer.
    return html.replace(/\n(?=<span class="line">)/g, '');
  } catch {
    return null;
  }
}
