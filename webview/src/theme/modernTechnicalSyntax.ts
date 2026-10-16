import type { ThemeRegistration } from 'shiki';

/** Shared by chat code cards and the review editor; the existing themes stay intact. */
export const MODERN_TECHNICAL_SYNTAX: ThemeRegistration = {
  name: 'ai-bridge-modern-technical',
  displayName: 'Modern Technical',
  type: 'dark',
  colors: {
    'editor.background': '#111416',
    'editor.foreground': '#e2e2e6',
    'editorLineNumber.foreground': '#a38c85',
    'editor.selectionBackground': '#55433d',
    'diffEditor.insertedTextBackground': '#9dccf21a',
    'diffEditor.removedTextBackground': '#ffb4ab1a',
  },
  tokenColors: [
    { scope: ['comment', 'punctuation.definition.comment'], settings: { foreground: '#a38c85' } },
    { scope: ['keyword', 'storage', 'punctuation.definition.template-expression'], settings: { foreground: '#ffb59e' } },
    { scope: ['string', 'entity.name.type', 'support.type', 'support.class', 'entity.name.namespace'], settings: { foreground: '#9dccf2' } },
    { scope: ['constant.numeric', 'constant.language', 'constant.character'], settings: { foreground: '#ffb782' } },
    { scope: ['entity.name.function', 'support.function'], settings: { foreground: '#ffb59e' } },
    { scope: ['variable', 'punctuation', 'meta.brace'], settings: { foreground: '#e2e2e6' } },
  ],
};
