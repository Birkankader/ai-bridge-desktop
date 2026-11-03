import { MODERN_TECHNICAL_SYNTAX } from '@/theme/modernTechnicalSyntax';
import { createHighlighter, bundledLanguages, type Highlighter } from 'shiki';
import type { BundledLanguage, BundledTheme } from 'shiki';
import type { CodeHighlighterPlugin } from 'streamdown';

// Streamdown exports the plugin interface but not its result type, so derive it
// from the interface rather than restating the shape and risking drift.
export type HighlightResult = NonNullable<ReturnType<CodeHighlighterPlugin['highlight']>>;

/** One block's tokens, or one viewed file's HTML. */
export interface TokensJob {
  kind: 'tokens';
  code: string;
  language: string;
}
export interface HtmlJob {
  kind: 'html';
  code: string;
  language: string;
  dark: boolean;
}
export type HighlightJob = TokensJob | HtmlJob;
export type HighlightRequest = HighlightJob & { id: number };
export type HighlightAnswer =
  | { id: number; result: HighlightResult | string }
  | { id: number; error: string };

// Shiki loads grammars as local chunks on demand. Keep its alias registry rather
// than maintaining an incomplete language list in the renderer.
export const THEMES: [BundledTheme, BundledTheme] = ['github-light', 'github-dark'];

// Shiki resolves aliases (`ts` → typescript) through this map, so membership
// here is the same question as "will Shiki accept this fence?".
export const isSupported = (language: string): language is BundledLanguage =>
  Object.prototype.hasOwnProperty.call(bundledLanguages, language);

let highlighter: Highlighter | null = null;
let highlighterPromise: Promise<Highlighter> | null = null;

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

export const loadLanguage = (language: BundledLanguage): Promise<void> => {
  let pending = languagePromises.get(language);
  if (!pending) {
    pending = loadHighlighter().then((core) => core.loadLanguage(language));
    languagePromises.set(language, pending);
  }
  return pending;
};

/** The highlighter, when this thread has already loaded the grammar for `language`. */
export const highlighterWith = (language: string): Highlighter | null =>
  highlighter?.getLoadedLanguages().includes(language) ? highlighter : null;

export const tokenize = (core: Highlighter, code: string, language: string): HighlightResult => {
  const result = core.codeToTokens(code, {
    lang: language as BundledLanguage,
    themes: { light: THEMES[0], dark: THEMES[1], modern: 'ai-bridge-modern-technical' },
  });
  return { tokens: result.tokens, fg: result.fg, bg: result.bg };
};

/** The same work wherever it runs: the highlighter's worker, or this thread when there is none. */
export async function runHighlightJob(job: HighlightJob): Promise<HighlightResult | string> {
  if (!isSupported(job.language)) throw new Error(`Unknown language: ${job.language}`);
  await loadLanguage(job.language);
  const core = await loadHighlighter();
  if (job.kind === 'tokens') return tokenize(core, job.code, job.language);
  const html = core.codeToHtml(job.code, {
    lang: job.language,
    theme: job.dark ? THEMES[1] : THEMES[0],
  });
  // Shiki separates its block line elements with a newline, and the surrounding
  // `<pre>` preserves it: each block already breaks the line, so that newline drew a
  // blank line after every one. Drop only those separators. A trailing newline in the
  // file is Shiki's own empty last line element and stays (editors show it too), and
  // CRLF is normalised away by the tokenizer.
  return html.replace(/\n(?=<span class="line">)/g, '');
}
