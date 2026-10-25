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
    },
  },
  {
    // Build tool configs run in Node.
    files: ['*.config.{js,ts}'],
    languageOptions: { globals: globals.node },
  },
);
