// Built WebView, real Chromium, isolated in-memory backend. No CLI/account calls.
// Run through build.sh wv-bench-startup <output.json> [pairs=10].
import { createServer } from 'node:http';
import { readFile, writeFile, mkdir } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { dirname, extname, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { homedir, platform, cpus } from 'node:os';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const dist = resolve(root, 'webview/dist');
const requireBackend = createRequire(resolve(root, 'backend/package.json'));
const { WebSocketServer } = requireBackend('ws');
const packages = process.env.PLAYWRIGHT_MODULE_DIR
  ?? resolve(homedir(), '.cache/codex-runtimes/codex-primary-runtime/dependencies/node/node_modules');
const { chromium } = createRequire(import.meta.url)(resolve(packages, 'playwright'));
const output = resolve(process.argv[2] ?? resolve(root, 'docs/performance/startup-browser.json'));
const pairs = Number(process.argv[3] ?? 10);
if (!Number.isInteger(pairs) || pairs < 1 || pairs > 50) throw new Error('pairs must be 1..50');
await readFile(resolve(dist, 'index.html')); // Fail before opening a browser if not built.

const requests = new Set();
function payloadFor(type) {
  requests.add(type);
  const values = {
    GET_SETTINGS: { settings: { uiLanguage: 'english', theme: 'dark', lowResourceMode: true, harness: 'claude', chatPagination: true }, overrides: [] },
    GET_CLAUDE_SETTINGS: { settings: {}, overrides: [] },
    GET_SESSIONS: { sessions: [], hasMore: false, nextOffset: 0 },
    GET_CLI_CONFIG: { controlResponse: { commands: [], models: [], agents: [] } },
    GET_ACCOUNT: { loggedIn: false, account: null },
    GET_ACCOUNTS: { accounts: [] },
    GET_RUNTIME_TASKS: { tasks: [], limit: 1 },
    GET_SCHEDULED_MESSAGES: { messages: [] },
    GET_CONVERSATION_ANNOTATIONS: { annotations: [] },
    GET_ANNOUNCEMENTS: { announcements: [] },
    GET_SPONSOR_STATUS: { isSponsor: false },
    GET_PROJECTS: { projects: [] },
    GET_RECENT_PROJECTS: { projects: [] },
    GET_TELEMETRY_CONSENT: { enabled: false },
    GET_EXTEND_KIT_INFO: { installed: false },
    GET_HARNESS_STATUS: { installed: true, available: true },
    GET_VERSION: { version: 'benchmark-fixture' },
  };
  return { status: 'ok', ...(values[type] ?? {}) };
}
const contentTypes = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2', '.json': 'application/json', '.svg': 'image/svg+xml' };
const server = createServer(async (req, res) => {
  try {
    const pathname = decodeURIComponent(new URL(req.url, 'http://localhost').pathname);
    let path = resolve(dist, `.${pathname}`);
    if (path !== dist && !path.startsWith(dist + sep)) { res.writeHead(403).end(); return; }
    if (!extname(path)) path = resolve(dist, 'index.html');
    const data = await readFile(path);
    res.writeHead(200, { 'Content-Type': contentTypes[extname(path)] ?? 'application/octet-stream',
      'Cache-Control': pathname.startsWith('/assets/') ? 'public, max-age=3600' : 'no-cache' });
    res.end(data);
  } catch { res.writeHead(404).end(); }
});
const wss = new WebSocketServer({ server });
wss.on('connection', socket => socket.on('message', data => {
  const message = JSON.parse(data.toString());
  if (message.requestId) socket.send(JSON.stringify({ type: 'ACK', requestId: message.requestId, payload: payloadFor(message.type) }));
}));
await new Promise(resolveReady => server.listen(0, '127.0.0.1', resolveReady));
const port = server.address().port;
let browser;
try {
  browser = await chromium.launch({ channel: process.env.BENCH_BROWSER_CHANNEL ?? 'msedge', headless: true });
  const rows = [];
  const errors = new Set();
  let diagnosticsSmoke;
  let settingsChunkSmoke = false;
  for (let pair = -1; pair < pairs; pair++) {
    // New context = empty browser HTTP cache; OS filesystem cache is NOT cold.
    const context = await browser.newContext({ viewport: { width: 1100, height: 800 } });
    await context.addInitScript(() => {
      localStorage.setItem('ai-bridge-auth-token', 'benchmark-fixture-only');
      window.__startupBench = { longTasks: [], editableMs: null };
      new PerformanceObserver(list => {
        for (const entry of list.getEntries()) window.__startupBench.longTasks.push(entry.duration);
      }).observe({ type: 'longtask', buffered: true });
      const check = () => {
        if (document.querySelector('[role="textbox"][contenteditable]:not([contenteditable="false"])')) {
          window.__startupBench.editableMs = performance.now();
        } else requestAnimationFrame(check);
      };
      requestAnimationFrame(check);
    });
    const page = await context.newPage();
    page.on('pageerror', error => errors.add(error.message));
    const cdp = await context.newCDPSession(page);
    await cdp.send('Performance.enable');
    // Playwright routing disables the HTTP cache. CDP blocks known external
    // HTTPS calls without interception; this is not a general network firewall.
    // The fixture serves assets and ACKs through its own loopback WebSocket.
    await cdp.send('Network.enable');
    await cdp.send('Network.setBlockedURLs', { urls: ['https://*', 'http://localhost:*'] });
    for (const mode of ['cold-context', 'warm-reload']) {
      if (mode === 'cold-context') await page.goto(`http://127.0.0.1:${port}/sessions/new?workingDir=C%3A%2Fbenchmark-fixture`, { waitUntil: 'load' });
      else await page.reload({ waitUntil: 'load' });
      await page.waitForFunction(() => window.__startupBench.editableMs !== null, null, { timeout: 15000 }).catch(async error => {
        console.error(JSON.stringify({ pageErrors: [...errors], rpcTypes: [...requests], body: (await page.locator('body').innerText()).slice(0, 2500), editors: await page.locator('[contenteditable]').evaluateAll(nodes => nodes.map(node => node.outerHTML.slice(0, 500))) }));
        throw error;
      });
      const input = page.locator('[role="textbox"][contenteditable]:not([contenteditable="false"])').first();
      await input.fill('benchmark draft');
      await page.waitForFunction(() => document.querySelector('button[title="Send message"]:not(:disabled)'));
      // Two paints let layout/long-task notifications settle, without a fixed sleep.
      const data = await page.evaluate(() => new Promise(resolveFrame => requestAnimationFrame(() => requestAnimationFrame(() => {
        const scripts = performance.getEntriesByType('resource').filter(entry => /\.js(?:\?|$)/.test(entry.name));
        resolveFrame({ ...window.__startupBench, draftSendEnabledMs: performance.now(),
          jsTransferBytes: scripts.reduce((sum, entry) => sum + entry.transferSize, 0),
          jsDecodedBytes: scripts.reduce((sum, entry) => sum + entry.decodedBodySize, 0),
          longTaskTotalMs: window.__startupBench.longTasks.reduce((sum, duration) => sum + duration, 0),
          navigation: performance.getEntriesByType('navigation')[0]?.toJSON(),
          resources: performance.getEntriesByType('resource').map(entry => ({
            path: new URL(entry.name).pathname, initiatorType: entry.initiatorType,
            startMs: entry.startTime, requestStartMs: entry.requestStart,
            responseStartMs: entry.responseStart, responseEndMs: entry.responseEnd,
            durationMs: entry.duration, transferBytes: entry.transferSize,
          })),
          domNodes: document.querySelectorAll('*').length,
          diagnostics: window.__aiBridgePerformance?.snapshot?.() ?? null });
      }))));
      const metrics = await cdp.send('Performance.getMetrics');
      const read = name => metrics.metrics.find(metric => metric.name === name)?.value ?? null;
      if (pair >= 0) rows.push({ pair, mode, ...data, jsHeapUsedBytes: read('JSHeapUsedSize'), scriptDurationSeconds: read('ScriptDuration') });
    }
    if (pair === pairs - 1) {
      // Separate functional checks, outside all timed samples. Verify both the
      // opt-in real milestones and local production chunk loading.
      await page.goto(`http://127.0.0.1:${port}/sessions/new?workingDir=C%3A%2Fbenchmark-fixture&diagnostics=performance`);
      await page.waitForFunction(() => window.__aiBridgePerformance?.snapshot().milestones['send-ready'] !== undefined);
      diagnosticsSmoke = await page.evaluate(() => window.__aiBridgePerformance.snapshot());
      await page.goto(`http://127.0.0.1:${port}/settings/general?workingDir=C%3A%2Fbenchmark-fixture`);
      await page.getByRole('textbox', { name: 'Language', exact: true }).waitFor();
      settingsChunkSmoke = true;
    }
    await context.close();
  }
  const percentile = (values, p) => values.sort((a, b) => a - b)[Math.ceil(values.length * p) - 1];
  const summary = Object.fromEntries(['cold-context', 'warm-reload'].map(mode => {
    const subset = rows.filter(row => row.mode === mode);
    return [mode, Object.fromEntries(['editableMs', 'draftSendEnabledMs', 'longTaskTotalMs', 'jsHeapUsedBytes', 'jsTransferBytes', 'jsDecodedBytes'].map(key =>
      [key, { p50: percentile(subset.map(row => row[key]), .5), p95: percentile(subset.map(row => row[key]), .95) }]))];
  }));
  const report = { timestamp: new Date().toISOString(), platform: platform(), cpu: cpus()[0]?.model,
    node: process.version, browser: browser.version(), pairs, fixture: 'new chat, English, fixed local ACK backend, no CLI/provider',
    caveats: ['Cold context empties browser cache only; OS caches may be warm.', 'draftSendEnabledMs includes automation typing and frame settling; not pure app startup.', 'Heap is V8 JS heap, not browser RSS or JVM/JCEF memory.', 'No real backend launch, CLI startup or provider latency is measured.'],
    summary, rows, diagnosticsSmoke, settingsChunkSmoke, pageErrors: [...errors], rpcTypes: [...requests].sort() };
  await mkdir(dirname(output), { recursive: true });
  await writeFile(output, JSON.stringify(report, null, 2) + '\n');
  console.log(JSON.stringify({ output, summary, pageErrors: report.pageErrors }, null, 2));
  if (errors.size) process.exitCode = 1;
} finally {
  await browser?.close();
  for (const socket of wss.clients) socket.terminate();
  await new Promise(resolveClosed => wss.close(resolveClosed));
  await new Promise(resolveClosed => server.close(resolveClosed));
}
