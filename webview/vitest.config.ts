import { defineConfig } from 'vitest/config';
import react from '@vitejs/plugin-react';
import { resolve } from 'path';

export default defineConfig({
  plugins: [react()],
  // The office shop's test reads the office server's catalog, so the two cannot drift apart.
  server: {
    fs: {
      allow: [
        __dirname,
        resolve(__dirname, '../desktop/src-tauri/browser-bridge'),
        resolve(__dirname, '../desktop/crates/ai-bridge-office-server/src'),
      ],
    },
  },
  resolve: {
    alias: {
      '@': resolve(__dirname, 'src'),
    },
  },
  test: {
    environment: 'jsdom',
    globals: true,
    setupFiles: ['./src/__tests__/setup.ts'],
    include: ['src/**/*.test.{ts,tsx}'],
    // CSS is excluded (replaced with empty strings) by default for speed.
    // streaming.css is opted back in so RTL-exception tests can assert real
    // computed styles (direction/unicode-bidi) on rendered code/katex nodes
    // instead of just checking class/data-attribute presence.
    // index.css is opted back in so the theme tests (odakContrast, bootPlaceholder, ...) can
    // read it via `?raw`; excluded, the import silently yields '' and their guards pass
    // vacuously.
    // fonts.css and the @fontsource weight sheets are opted in for the same
    // reason: theme/__tests__/fonts.css.test.ts compares the first against the
    // second, and an excluded sheet would read as '' and pass vacuously.
    // Any stylesheet read as text (`?raw`) is opted in too, so
    // theme/__tests__/typeScale.css.test.ts can read every sheet; a component's
    // own `import './x.css'` stays excluded.
    css: {
      include: [/streaming\.css/, /index\.css/, /theme\/fonts\.css/, /@fontsource\/[^/]+\/\d+\.css/, /\.css\?raw/],
    },
    reporters: ['default', 'html'],
    outputFile: {
      html: './html/index.html',
    },
    coverage: {
      provider: 'v8',
      reporter: ['text', 'html'],
      reportsDirectory: './coverage',
      thresholds: {
        statements: 25,
        branches: 60,
        functions: 29,
        lines: 25,
      },
    },
  },
});
