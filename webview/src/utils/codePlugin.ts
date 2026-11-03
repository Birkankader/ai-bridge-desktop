import { bundledLanguages, type BundledLanguage } from 'shiki';
import type { CodeHighlighterPlugin } from 'streamdown';
import {
    THEMES,
    highlighterWith,
    isSupported,
    loadLanguage,
    runHighlightJob,
    tokenize,
    type HighlightResult,
} from './highlightCore';
import { highlightWorkerAvailable, runOnWorker } from './highlightPool';

// Streamdown ships no highlighter of its own: `<Streamdown shikiTheme={...}>`
// only names the themes, and the code block falls back to one span per line
// with `color: inherit` unless `plugins.code` supplies an actual highlighter
// (issue #282). This module is that highlighter.
//
// Tokenizing happens on a worker, so a large block cannot freeze the window. When
// no worker can run, it happens here, where it is synchronous: these two bound both
// source length and pathological long lines on that path.
export const MAX_HIGHLIGHT_CHARACTERS = 16 * 1024;
export const MAX_HIGHLIGHT_LINE_CHARACTERS = 2 * 1024;
// On a worker the source may be larger. What is left to bound is the spans React
// draws for it. Larger blocks retain every byte and Copy/Wrap through plain rendering.
export const MAX_WORKER_HIGHLIGHT_CHARACTERS = 128 * 1024;
export const MAX_WORKER_HIGHLIGHT_LINE_CHARACTERS = 16 * 1024;

function withinBudget(source: string, maxCharacters: number, maxLine: number): boolean {
    if (source.length > maxCharacters) return false;
    let lineStart = 0;
    for (let index = 0; index <= source.length; index++) {
        if (index - lineStart > maxLine) return false;
        if (source.charCodeAt(index) === 10) lineStart = index + 1;
    }
    return true;
}

const withinMainThreadBudget = (source: string) =>
    withinBudget(source, MAX_HIGHLIGHT_CHARACTERS, MAX_HIGHLIGHT_LINE_CHARACTERS);
const withinWorkerBudget = (source: string) =>
    withinBudget(source, MAX_WORKER_HIGHLIGHT_CHARACTERS, MAX_WORKER_HIGHLIGHT_LINE_CHARACTERS);

// What a worker answered, so a block drawn again (scrolled back to, a chat reopened)
// keeps its colour at once instead of flashing plain. Bounded by source length.
const MAX_REMEMBERED_CHARACTERS = 2 * 1024 * 1024;
const remembered = new Map<string, HighlightResult>();
let rememberedCharacters = 0;

const keyOf = (code: string, language: string) => `${language}\u0000${code}`;

function recall(key: string): HighlightResult | undefined {
    const result = remembered.get(key);
    if (result) {
        remembered.delete(key);
        remembered.set(key, result);
    }
    return result;
}

function remember(key: string, result: HighlightResult) {
    if (remembered.has(key)) return;
    remembered.set(key, result);
    rememberedCharacters += key.length;
    for (const oldest of remembered.keys()) {
        if (rememberedCharacters <= MAX_REMEMBERED_CHARACTERS) break;
        remembered.delete(oldest);
        rememberedCharacters -= oldest.length;
    }
}

// A grammar that fails to load must not take the chat down with it: the block simply
// stays on Streamdown's uncoloured fallback, which is how every block looked before
// this plugin.
async function colourOnMainThread(code: string, language: BundledLanguage): Promise<HighlightResult | null> {
    if (!withinMainThreadBudget(code)) return null;
    try {
        return await runHighlightJob({ kind: 'tokens', code, language }) as HighlightResult;
    } catch {
        return null;
    }
}

const running = new Map<string, Promise<HighlightResult | null>>();

/** One block's tokens, or null for plain text. Always settles. */
export function highlightTokens(code: string, language: string): Promise<HighlightResult | null> {
    if (!isSupported(language) || !withinWorkerBudget(code)) return Promise.resolve(null);
    const key = keyOf(code, language);
    const known = recall(key);
    if (known) return Promise.resolve(known);
    if (!highlightWorkerAvailable()) return colourOnMainThread(code, language);
    let pending = running.get(key);
    if (!pending) {
        pending = runOnWorker({ kind: 'tokens', code, language })
            .then((result) => {
                if (result) remember(key, result);
                return result;
            })
            // A worker that failed to load or died: this block goes the way it always went.
            .catch(() => colourOnMainThread(code, language))
            .finally(() => running.delete(key));
        running.set(key, pending);
    }
    return pending;
}

export const code: CodeHighlighterPlugin = {
    name: 'shiki',
    type: 'code-highlighter',

    // Null and then the callback, the contract Streamdown documents for async
    // highlighters; a block a worker has already coloured answers synchronously, which
    // is what keeps re-renders from flashing back to uncoloured text. Without a worker
    // it is synchronous once the grammar is loaded, as it always was.
    highlight: (options, callback) => {
        const language = options.language as string;
        if (!isSupported(language)) return null;
        const known = recall(keyOf(options.code, language));
        if (known) return known;
        if (!highlightWorkerAvailable() || !callback) {
            if (!withinMainThreadBudget(options.code)) return null;
            const core = highlighterWith(language);
            if (core) return tokenize(core, options.code, language);
        }
        if (callback) {
            void highlightTokens(options.code, language).then((result) => {
                if (result) callback(result);
            });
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
  const job = { kind: 'html', code: source, language, dark } as const;
  try {
    if (highlightWorkerAvailable()) {
      try {
        return await runOnWorker(job);
      } catch {
        // No worker could do it: the same work here, as before there was one.
      }
    }
    await loadLanguage(language);
    return await runHighlightJob(job) as string;
  } catch {
    return null;
  }
}
