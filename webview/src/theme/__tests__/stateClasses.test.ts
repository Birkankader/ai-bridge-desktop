/**
 * An error, warning, success or info colour that a component names is one the theme has.
 *
 * Tailwind writes no rule for a class it does not know and says nothing: `text-status-error` stood on
 * the error lines of the Office and of Settings for weeks, and they were drawn as ordinary text.
 */
import { describe, expect, it } from 'vitest';
import tailwindConfig from '../../../tailwind.config.js?raw';

const sources = import.meta.glob<string>(['../../**/*.{ts,tsx}', '!../../**/__tests__/**'], { query: '?raw', import: 'default', eager: true });
const states = new Set([...tailwindConfig.matchAll(/^\s*'([a-z]+-(?:bg|fg|border))':\s*'[^']*var\(--state-/gm)].map(([, name]) => `state-${name}`));
const NAMED = /\b(?:text|bg|border|ring|fill|stroke)-([a-z]+-(?:error|warning|success|info|pending)(?:-[a-z]+)?)\b/g;

describe('state colours', () => {
  it('are named as the theme names them', () => {
    expect(states).toContain('state-error-fg');
    const unknown = Object.entries(sources)
      .flatMap(([file, text]) => [...text.matchAll(NAMED)].filter(([, name]) => !states.has(name)).map(([used]) => `${file}: ${used}`));
    expect(unknown).toEqual([]);
  });
});
