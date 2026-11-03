import { defineConfig, loadEnv } from 'vite';
import react from '@vitejs/plugin-react';
import { resolve } from 'path';

// Only variables with these prefixes are exposed to client code via
// import.meta.env. An unprefixed value (e.g. a secret in the root .env)
// is never read here, so it can never reach the webview bundle. Prefix presence
// = webview exposure.
const ENV_PREFIX = ['VITE_', 'AI_BRIDGE_PUBLIC_'];

export default defineConfig(({ mode }) => {
  // build.sh exports BUILD_ENV and loads the root .env into process.env; loadEnv
  // picks up the prefixed keys from there. Falls back to vite's own mode when run
  // directly (e.g. `vite dev`). loadEnv only returns ENV_PREFIX vars.
  const effectiveMode = process.env.BUILD_ENV || mode;
  const env = loadEnv(effectiveMode, __dirname, ENV_PREFIX);

  return {
  envPrefix: ENV_PREFIX,
  define: {
    // Re-expose the prefix-filtered env as import.meta.env.* (vite's own mode is
    // left unchanged, so we inject explicitly).
    ...Object.fromEntries(
      Object.entries(env).map(([k, v]) => [`import.meta.env.${k}`, JSON.stringify(v)]),
    ),
  },
  plugins: [react()],
  // The highlighter's worker loads grammars as chunks on demand, which a classic worker cannot.
  worker: { format: 'es' },
  base: '/',
  // The dev server of `desktop-dev`: Tauri's `devUrl` (desktop/src-tauri/tauri.conf.json) points at this port.
  // The app talks to its host over Tauri IPC, so there is nothing to proxy.
  server: {
    host: true,
    port: 5173,
  },
  build: {
    // The floor the code is transpiled for. The desktop webviews (WebView2, WebKit) are newer;
    // raising it is a separate decision.
    target: "chrome104",
    cssTarget: "chrome104",
    outDir: 'dist',
    emptyOutDir: true,
    assetsInlineLimit: 10240,
    rollupOptions: {
      output: {
        entryFileNames: 'assets/[name]-[hash].js',
        chunkFileNames: 'assets/[name]-[hash].js',
        assetFileNames: 'assets/[name]-[hash][extname]',
        // Keep code splitting (Rollup's default): lazy views (Settings, Diff, …) and the
        // per-locale i18n catalogs load as separate chunks. A chunk that 404s after an upgrade is
        // handled by ErrorBoundary, which reloads once (sessionStorage-guarded) to fetch the new build.
        inlineDynamicImports: false,
      }
    }
  },
  resolve: {
    alias: {
      '@': resolve(__dirname, 'src')
    }
  }
  };
});
