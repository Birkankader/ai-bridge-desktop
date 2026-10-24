// Synthetic, loopback-only data source for the unmodified production ChatPage.
// No CLI, account, project files or user session files are read or written.
// Import from the JCEF/CDP harness; run harnesses through scripts/build.sh.
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { dirname, extname, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { EventEmitter } from 'node:events';
import { setTimeout as delay } from 'node:timers/promises';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const requireBackend = createRequire(resolve(root, 'backend/package.json'));
const { WebSocketServer, WebSocket } = requireBackend('ws');
const fixtureSessionId = 'jcef-performance-fixture';
const fixtureWorkingDir = 'C:/ai-bridge-performance-fixture';
const fixtureToken = 'synthetic-loopback-fixture-only';
const epoch = Date.UTC(2020, 0, 1);
const contentTypes = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2', '.json': 'application/json', '.svg': 'image/svg+xml' };

/** Exactly N CLI-shaped source entries, including hidden results/checkpoints. */
export function createConversationFixture(entryCount, { sessionId = fixtureSessionId, workingDir = fixtureWorkingDir } = {}) {
  if (![100, 1000, 10000].includes(entryCount)) throw new Error('entryCount must be 100, 1000 or 10000');
  const uuidAt = index => `fixture-${entryCount}-${String(index).padStart(5, '0')}`;
  return Array.from({ length: entryCount }, (_, index) => {
    const turn = Math.floor(index / 10);
    const offset = index % 10;
    const common = { uuid: uuidAt(index), parentUuid: index ? uuidAt(index - 1) : null,
      sessionId, cwd: workingDir, timestamp: new Date(epoch + index * 1000).toISOString() };
    const toolId = `fixture-tool-${turn}-${offset < 5 ? 'read' : 'bash'}`;
    if (offset === 0 || offset === 5) return { ...common, type: 'user', message: { role: 'user',
      content: offset === 0 ? `Inspect module ${turn} and explain its behavior.`
        : `Review the result for module ${turn}. Keep the original field names and summarize the validation.` } };
    if (offset === 1) return { ...common, type: 'file-history-snapshot', messageId: uuidAt(index - 1),
      snapshot: { messageId: uuidAt(index - 1), trackedFileBackups: {}, timestamp: common.timestamp }, isSnapshotUpdate: false };
    if (offset === 2 || offset === 6) return { ...common, type: 'assistant', message: { role: 'assistant', content: [
      { type: 'tool_use', id: toolId, name: offset === 2 ? 'Read' : 'Bash',
        input: offset === 2 ? { file_path: `/fixture/module-${turn}.ts` } : { command: `printf "module ${turn}"` } },
    ] } };
    if (offset === 3 || offset === 7) return { ...common, type: 'user', message: { role: 'user', content: [
      { type: 'tool_result', tool_use_id: toolId, content: offset === 3
        ? `export function module${turn}(value: number) {\n  return value + ${turn};\n}\n`.repeat(6)
        : `module ${turn}: fixture validation complete\n`.repeat(6) },
    ] } };
    const text = offset === 4
      ? `### Module ${turn}\n\nThe original request is preserved. This synthetic reply contains paragraphs, a list and code to exercise the production Markdown renderer.\n\n- Input stays unchanged.\n- Results remain associated with the tool call.\n\n\`\`\`typescript\nexport const module${turn} = (value: number) => value + ${turn};\n\`\`\`\n`
      : offset === 8
        ? `The fixture validation for module ${turn} is complete. ` + 'The local result is deterministic and requires no external service. '.repeat(4)
        : `| Check | Result |\n| --- | --- |\n| Module ${turn} | Passed |\n| Source fields | Preserved |\n\nThis is generated benchmark content.`;
    return { ...common, type: 'assistant', message: { role: 'assistant', content: [
      ...(offset === 8 ? [{ type: 'thinking', thinking: 'Compare the inputs and check the expected fixture output.', durationMillis: 1200 }] : []),
      { type: 'text', text },
    ] } };
  });
}

/**
 * startFixture({ dist, port?, entryCount?, lowResourceMode?, chatPagination? })
 * Returns origin, url(), setHistory(), stream(), waitForClient(), stats(), shutdown().
 * setHistory replaces fixture data and pushes SESSION_LOADED to loaded clients.
 * stream sends USER_MESSAGE_BROADCAST + ordinary CLI_EVENT envelopes at a fixed
 * server cadence; its send timestamps do not claim that the UI painted a delta.
 */
export async function startFixture({ dist, port = 0, entryCount = 100,
  lowResourceMode = true, chatPagination = false, workingDir = fixtureWorkingDir,
  sessionId = fixtureSessionId, token = fixtureToken, pairCode = 'synthetic-fixture' } = {}) {
  if (!dist) throw new Error('dist is required: use the production webview/dist directory');
  const distRoot = resolve(dist);
  await readFile(resolve(distRoot, 'index.html'));
  let history = createConversationFixture(entryCount, { sessionId, workingDir });
  let run = 0;
  let closed = false;
  let shutdownPromise;
  let streamController;
  let logMessages = 0;
  const clients = new Map();
  const events = new EventEmitter();
  const requests = new Set();
  const connections = new Set();
  const requestCounts = new Map();
  const errors = [];
  const loads = [];
  const send = (socket, type, payload, requestId) => {
    if (socket.readyState !== WebSocket.OPEN) return false;
    socket.send(JSON.stringify({ type, ...(requestId ? { requestId } : {}), payload, timestamp: Date.now() }));
    return true;
  };
  const sessionMeta = () => ({ sessionId, title: `Synthetic conversation (${history.length} source entries)`,
    createdAt: new Date(epoch).toISOString(), lastTimestamp: history.at(-1).timestamp,
    messageCount: history.length, isSidechain: false, projectPath: workingDir, sessionDir: workingDir });
  const loadedPayload = ({ beforeUuid, limit, prepend = false } = {}) => {
    const found = beforeUuid ? history.findIndex(message => message.uuid === beforeUuid) : history.length;
    const end = found < 0 ? history.length : found;
    // The production UI sends 1_000_000 after pagination=false is resolved.
    // Honor the fixture setting when that limit is omitted too, so startup
    // ordering cannot silently turn a 10k render scenario into its last 50 rows.
    const count = Number.isInteger(limit) && limit > 0 ? limit : chatPagination ? 50 : history.length;
    const start = Math.max(0, end - count);
    return { sessionId, messages: history.slice(start, end), hasMore: start > 0,
      oldestUuid: history[start]?.uuid, prepend, lastReportedMode: 'default',
      ...(!prepend ? { pendingControlRequests: [] } : {}) };
  };
  const payloadFor = type => {
    const values = {
      GET_SETTINGS: { settings: { uiLanguage: 'english', theme: 'dark', lowResourceMode, harness: 'claude', chatPagination }, overrides: [] },
      GET_CLAUDE_SETTINGS: { settings: {}, overrides: [] },
      GET_SESSIONS: { sessions: [sessionMeta()], hasMore: false, nextOffset: 1, total: 1 },
      GET_CLI_CONFIG: { controlResponse: { commands: [], models: [], agents: [] } },
      GET_ACCOUNT: { loggedIn: false, account: null }, GET_ACCOUNTS: { accounts: [] },
      GET_RUNTIME_TASKS: { tasks: [], limit: 1 }, GET_SCHEDULED_MESSAGES: { messages: [] },
      GET_CONVERSATION_ANNOTATIONS: { annotations: [] }, GET_ANNOUNCEMENTS: { announcements: [] },
      GET_SPONSOR_STATUS: { isSponsor: false }, GET_PROJECTS: { projects: [] }, GET_RECENT_PROJECTS: { projects: [] },
      GET_TELEMETRY_CONSENT: { enabled: false }, GET_EXTEND_KIT_INFO: { installed: false },
      GET_HARNESS_STATUS: { installed: true, available: true, harnesses: [] }, GET_VERSION: { version: 'synthetic-jcef-fixture' },
    };
    return { status: 'ok', ...(values[type] ?? {}) };
  };
  const server = createServer(async (request, response) => {
    try {
      const pathname = decodeURIComponent(new URL(request.url, 'http://127.0.0.1').pathname);
      if (request.method === 'POST' && pathname === '/pair') {
        // Fixture credentials authorize no real backend capabilities.
        request.resume();
        response.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
        response.end(JSON.stringify({ token }));
        return;
      }
      if (request.method !== 'GET' && request.method !== 'HEAD') { response.writeHead(405).end(); return; }
      let path = resolve(distRoot, `.${pathname}`);
      if (path !== distRoot && !path.startsWith(distRoot + sep)) { response.writeHead(403).end(); return; }
      if (!extname(path)) path = resolve(distRoot, 'index.html');
      const bytes = await readFile(path);
      response.writeHead(200, { 'Content-Type': contentTypes[extname(path)] ?? 'application/octet-stream',
        'Cache-Control': pathname.startsWith('/assets/') ? 'public, max-age=3600' : 'no-cache' });
      response.end(request.method === 'HEAD' ? undefined : bytes);
    } catch { response.writeHead(404).end(); }
  });
  // Include incomplete HTTP requests and upgraded WS connections. Idle-only
  // HTTP cleanup misses a browser upload/body or a partially received header.
  server.on('connection', socket => {
    if (closed) { socket.destroy(); return; }
    connections.add(socket);
    socket.once('close', () => connections.delete(socket));
  });
  const wss = new WebSocketServer({ server });
  wss.on('connection', (socket, request) => {
    const pathname = new URL(request.url, 'http://127.0.0.1').pathname;
    if (pathname === '/logs') { socket.on('message', () => { logMessages++; }); return; }
    if (pathname !== '/ws') { socket.close(1008, 'Fixture supports /ws and /logs only'); return; }
    clients.set(socket, { loaded: false });
    events.emit('clients');
    socket.on('close', () => { clients.delete(socket); events.emit('clients'); });
    socket.on('message', data => {
      try {
        const message = JSON.parse(data.toString());
        const { type, requestId, payload = {} } = message;
        requests.add(type);
        requestCounts.set(type, (requestCounts.get(type) ?? 0) + 1);
        if (['LOAD_SESSION', 'LOAD_OLDER_MESSAGES', 'RECLAIM_SESSION'].includes(type)) {
          const prepend = type === 'LOAD_OLDER_MESSAGES';
          const loaded = payload.sessionId && payload.sessionId !== sessionId
            ? { sessionId: payload.sessionId, messages: [], notFound: true, hasMore: false }
            : loadedPayload({ beforeUuid: payload.beforeUuid, limit: payload.limit, prepend });
          send(socket, 'SESSION_LOADED', loaded);
          loads.push({ type, requestedLimit: payload.limit ?? null, sourceEntries: loaded.messages.length,
            firstUuid: loaded.messages[0]?.uuid ?? null, lastUuid: loaded.messages.at(-1)?.uuid ?? null,
            prepend, hasMore: loaded.hasMore });
          if (loads.length > 100) loads.shift();
          clients.get(socket).loaded = payload.sessionId === sessionId;
          events.emit('clients');
        } else if (type === 'GET_IDE_ROOT') {
          send(socket, 'IDE_ROOT', { ideRoot: workingDir });
        } else if (type === 'SEND_MESSAGE') {
          if (requestId) send(socket, 'ERROR', { error: 'Synthetic fixture: use harness.stream(); no CLI is available.' }, requestId);
          return;
        }
        if (requestId) send(socket, 'ACK', payloadFor(type), requestId);
      } catch (error) {
        if (errors.length < 20) errors.push(String(error.message ?? error));
      }
    });
  });
  await new Promise((resolveReady, reject) => {
    server.once('error', reject);
    server.listen(port, '127.0.0.1', () => { server.off('error', reject); resolveReady(); });
  });
  const actualPort = server.address().port;
  const origin = `http://127.0.0.1:${actualPort}`;
  const loadedClients = () => [...clients].filter(([socket, state]) => state.loaded && socket.readyState === WebSocket.OPEN).map(([socket]) => socket);
  return {
    origin, port: actualPort, sessionId, workingDir, requests,
    url({ diagnostics = true } = {}) {
      const params = new URLSearchParams({ workingDir, pair: pairCode });
      if (diagnostics) params.set('diagnostics', 'performance');
      return `${origin}/sessions/${encodeURIComponent(sessionId)}?${params}`;
    },
    stats() { return { entryCount: history.length, connectedClients: clients.size, loadedClients: loadedClients().length,
      logMessages, requests: Object.fromEntries(requestCounts), loads: loads.map(load => ({ ...load })), errors: [...errors] }; },
    waitForClient({ loaded = true, timeoutMs = 15000 } = {}) {
      return new Promise((resolveReady, reject) => {
        let timer;
        const check = () => {
          const count = loaded ? loadedClients().length : clients.size;
          if (closed || count) {
            clearTimeout(timer); events.off('clients', check);
            if (closed) reject(new Error('Fixture closed')); else resolveReady(count);
          }
        };
        timer = setTimeout(() => { events.off('clients', check); reject(new Error('Timed out waiting for fixture client')); }, timeoutMs);
        events.on('clients', check);
        check();
      });
    },
    setHistory(nextEntryCount, { broadcast = true } = {}) {
      if (streamController) throw new Error('Wait for stream() before replacing fixture history');
      history = createConversationFixture(nextEntryCount, { sessionId, workingDir });
      const payload = loadedPayload({ limit: history.length });
      if (broadcast) for (const socket of loadedClients()) send(socket, 'SESSION_LOADED', payload);
      return { entryCount: history.length, firstUuid: history[0].uuid, lastUuid: history.at(-1).uuid };
    },
    async stream({ deltaCount = 40, intervalMs = 16 } = {}) {
      if (![40, 100].includes(deltaCount)) throw new Error('deltaCount must be 40 or 100');
      if (!Number.isFinite(intervalMs) || intervalMs < 0 || intervalMs > 1000) throw new Error('intervalMs must be 0..1000');
      if (streamController) throw new Error('A fixture stream is already running');
      const targets = loadedClients();
      if (!targets.length) throw new Error('Load the fixture session before stream()');
      const controller = new AbortController();
      streamController = controller;
      const streamId = ++run;
      const emit = (type, payload) => targets.forEach(socket => send(socket, type, payload));
      const cli = payload => emit('CLI_EVENT', payload);
      const event = inner => cli({ type: 'stream_event', session_id: sessionId, event: inner });
      const startedAtEpochMs = Date.now();
      const sent = [];
      let text = '';
      try {
        emit('USER_MESSAGE_BROADCAST', { sessionId, userMessageId: `fixture-stream-${streamId}-user`,
          content: `Continue fixture stream ${streamId}.`, deliveryState: 'sent' });
        cli({ type: 'system', subtype: 'init', session_id: sessionId, model: 'fixture-model', tools: [] });
        event({ type: 'message_start', message: { id: `fixture-api-${streamId}`, role: 'assistant', content: [] } });
        event({ type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } });
        for (let index = 1; index <= deltaCount; index++) {
          if (intervalMs) await delay(intervalMs, undefined, { signal: controller.signal });
          if (controller.signal.aborted) throw new Error('Fixture stream stopped');
          const marker = `fixture-delta-${streamId}-${String(index).padStart(4, '0')}`;
          const delta = `${marker}: The deterministic streamed reply continues.\n\n`;
          text += delta;
          sent.push({ index, marker, sentAtEpochMs: Date.now() });
          event({ type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: delta } });
        }
        event({ type: 'content_block_stop', index: 0 });
        cli({ type: 'assistant', uuid: `fixture-stream-${streamId}-assistant`, session_id: sessionId,
          timestamp: new Date().toISOString(), message: { id: `fixture-api-${streamId}`, role: 'assistant', content: [{ type: 'text', text }] } });
        event({ type: 'message_stop' });
        cli({ type: 'result', subtype: 'success', session_id: sessionId, is_error: false, num_turns: 1,
          total_cost_usd: 0, duration_ms: Date.now() - startedAtEpochMs, usage: { input_tokens: 0, output_tokens: 0 } });
        return { streamId, deltaCount, intervalMs, startedAtEpochMs, endedAtEpochMs: Date.now(),
          lastMarker: sent.at(-1).marker, sent, text };
      } finally { if (streamController === controller) streamController = undefined; }
    },
    async shutdown() {
      if (shutdownPromise) return shutdownPromise;
      closed = true;
      streamController?.abort();
      events.emit('clients');
      shutdownPromise = new Promise((resolveClosed, rejectClosed) => {
        let pending = 2;
        const timer = setTimeout(() => rejectClosed(new Error('Fixture shutdown timed out')), 2000);
        timer.unref();
        const finish = error => {
          if (error) { clearTimeout(timer); rejectClosed(error); return; }
          if (--pending === 0) { clearTimeout(timer); resolveClosed(); }
        };
        // Stop accepting first; do not await either server before releasing its
        // clients. No teardown waits for a peer's HTTP body or WS close reply.
        server.close(finish);
        wss.close(finish);
        for (const socket of wss.clients) socket.terminate();
        server.closeAllConnections?.();
        for (const socket of connections) socket.destroy();
      });
      return shutdownPromise;
    },
  };
}
