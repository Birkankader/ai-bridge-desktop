// ESLint for the webview: `bash ./scripts/build.sh wv-lint` runs tsc, then this.
// typescript-eslint's recommended rules without type information, plus the two
// classic React hooks rules (not the React Compiler rules of the plugin's
// recommended preset).
import js from '@eslint/js';
import { defineConfig, globalIgnores } from 'eslint/config';
import reactHooks from 'eslint-plugin-react-hooks';
import globals from 'globals';
import tseslint from 'typescript-eslint';

export default defineConfig(
  // Build output, test reports and paths .gitignore keeps out of the repo, so
  // a local run lints what CI lints.
  globalIgnores(['dist/', 'coverage/', 'html/', 'vite.config.js', 'vite.config.d.ts']),
  js.configs.recommended,
  tseslint.configs.recommended,
  {
    linterOptions: { reportUnusedDisableDirectives: 'error' },
    languageOptions: { globals: globals.browser },
    plugins: { 'react-hooks': reactHooks },
    rules: {
      // Same rule as tsc's noUnusedLocals/noUnusedParameters: a leading
      // underscore marks a name that is unused on purpose.
      '@typescript-eslint/no-unused-vars': ['error', {
        args: 'all',
        argsIgnorePattern: '^_',
        caughtErrors: 'all',
        caughtErrorsIgnorePattern: '^_',
        destructuredArrayIgnorePattern: '^_',
        varsIgnorePattern: '^_',
        ignoreRestSiblings: true,
      }],
      // A `let` that a closure reads before its one assignment cannot be const.
      'prefer-const': ['error', { ignoreReadBeforeAssign: true }],
      'react-hooks/rules-of-hooks': 'error',
      // A warning in the editor; `--max-warnings 0` in the lint script makes it fail the build.
      'react-hooks/exhaustive-deps': 'warn',
      // Font sizes come from the type scale in src/index.css (`text-caption`,
      // `var(--font-label)` …): a number of its own, px above all, ignores the
      // Font size setting and splits the scale again.
      'no-restricted-syntax': ['error',
        {
          selector: 'Literal[value=/text-\\[[0-9.]+(px|rem)\\]/]',
          message: 'Use a step of the type scale (text-caption, text-label, text-body …), not a font size of its own.',
        },
        {
          selector: 'TemplateElement[value.raw=/text-\\[[0-9.]+(px|rem)\\]/]',
          message: 'Use a step of the type scale (text-caption, text-label, text-body …), not a font size of its own.',
        },
        {
          // `fontSize: 11`, `fontSize: '11px'`: the raw text starts with a digit, quoted or not.
          selector: 'Property[key.name="fontSize"] > Literal[raw=/^[\'"]?[0-9.]/]',
          message: 'Use var(--font-<step>) from the type scale, not a font size of its own.',
        },
      ],
    },
  },
  {
    // Tests may name the sizes they check.
    files: ['**/__tests__/**', '**/*.test.{ts,tsx}'],
    rules: { 'no-restricted-syntax': 'off' },
  },
  {
    // The scenes of another project, kept as they came (src/theme/scenes/LICENSE).
    files: ['src/theme/scenes/*.js'],
    rules: { 'prefer-const': 'off', '@typescript-eslint/no-unused-vars': 'off' },
  },
  {
    // Build tool configs run in Node.
    files: ['*.config.{js,ts}'],
    languageOptions: { globals: globals.node },
  },
);
