import { defineConfig, loadEnv } from 'vite';
import react from '@vitejs/plugin-react';
import { resolve } from 'path';

const backendPort = process.env.BACKEND_PORT ?? '19846';

// Only variables with these prefixes are exposed to client code via
// import.meta.env. An unprefixed value (e.g. a backend secret in the root .env)
// is never read here, so it can never reach the webview bundle. Prefix presence
// = browser exposure.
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
  base: '/',
  server: {
    host: true,
    port: 5173,
    allowedHosts: [
      '.trycloudflare.com',
    ],
    proxy: {
      // Proxy WebSocket requests to the Node.js backend
      '/ws': {
        target: `ws://localhost:${backendPort}`,
        ws: true,
      },
      '/logs': {
        target: `ws://localhost:${backendPort}`,
        ws: true,
      },
      // Proxy the HTTP endpoints to the backend too — without this vite returns 404.
      // /pair: pairing code <-> token exchange (the only auth path for remote/tunnel access). If it
      // isn't proxied, even a correct code fails with 404 over the dev tunnel.
      // /version: backend health/version check.
      '/pair': {
        target: `http://localhost:${backendPort}`,
      },
      '/version': {
        target: `http://localhost:${backendPort}`,
      },
    },
  },
  build: {
    // IDEA 2023.1 bundles Chromium 104 in JCEF.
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
        // Keep code splitting (Rollup's default): lazy views (Settings, Diff, Tunnel, …) and the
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
