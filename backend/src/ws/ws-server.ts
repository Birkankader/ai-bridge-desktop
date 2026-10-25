import { createServer, type Server, type IncomingMessage, type ServerResponse } from 'http';
import { readFile } from 'fs/promises';
import { join, extname, resolve, sep } from 'path';
import { timingSafeEqual } from 'crypto';
import { WebSocketServer, type WebSocket } from 'ws';
import { authToken } from '../config/environment';
import { APP_ID, APP_NAME, APP_VENDOR } from '../config/identity';
import { ConnectionManager } from './connection-manager';
import { handleEditorContextRequest } from './editor-context-route';
import { handleIdeSelectionRequest } from './ide-selection-route';
import { handleStatusRequest } from './status-route';
import type { Bridge } from '../bridge/bridge-interface';
import type { IPCMessage } from '../core/types';
import { ClientEnv, MessageType } from '../shared';
import { isJetBrainsMode } from '../config/environment';
import { getPluginVersion } from '../core/handlers/getVersion';
import { cancelLogin } from '../core/handlers/login';
import { cancelAllMcpLogins } from '../core/features/mcp-login';
import { releaseDictation } from '../core/handlers/dictation';
import { unwatchAllForConnection } from '../core/features/backgroundTaskOutputWatcher';
import { reportBackendError, trackActivity } from '../core/features/telemetry';
import { tunnelPairing, issueLocalPairCode } from '../core/features/tunnel-pairing';
import { LogWebSocketServer } from '../logging/log-ws';
import { WebSocketRequestFlow } from './request-flow';

const ALLOWED_WS_ORIGINS = new Set([
  'http://localhost',
  'http://127.0.0.1',
  'https://localhost',
  'https://127.0.0.1',
]);

const ALLOWED_TUNNEL_SUFFIXES = [
  '.trycloudflare.com',
];

/** Origins that are implicitly safe (no origin header, or JCEF file:// loads) */
function isImplicitlyAllowedOrigin(origin: string | undefined): boolean {
  // No Origin header — e.g. same-origin requests, non-browser clients
  if (!origin) return true;
  // JCEF may set origin to the literal string "null" (file:// or data: origins)
  if (origin === 'null') return true;
  // file:// protocol — JCEF local page loads
  if (origin.startsWith('file://')) return true;
  return false;
}

/** Bind hosts that keep the backend on the local machine only. */
const LOOPBACK_BIND_HOSTS = new Set(['127.0.0.1', 'localhost', '::1', '']);

/** True when the server is bound to a non-loopback address (e.g. `ccg run -b 0.0.0.0`). */
export function isNonLoopbackBind(host: string | undefined): boolean {
  return !LOOPBACK_BIND_HOSTS.has(host ?? '');
}

/**
 * Origin validation — shared by /ws and /logs.
 *
 * `allowSameOrigin` is true only when the operator explicitly chose a non-loopback bind
 * (`ccg run -b <addr>`). In that case an Origin whose host exactly matches the Host header the
 * request arrived on (strict same-origin) is allowed — this opens the real-world path where
 * another device on the LAN connects to `http://<this machine's IP>:19846`. With the default
 * loopback bind this relaxation is off, so DNS rebinding (an attacker domain rebinding to our
 * host) is still blocked.
 */
export function validateOrigin(
  origin: string | undefined,
  requestHost?: string,
  allowSameOrigin = false,
): boolean {
  if (isImplicitlyAllowedOrigin(origin)) return true;
  try {
    const url = new URL(origin!);
    const normalized = `${url.protocol}//${url.hostname}`;
    if (ALLOWED_WS_ORIGINS.has(normalized)) return true;
    if (ALLOWED_TUNNEL_SUFFIXES.some((suffix) => url.hostname.endsWith(suffix))) return true;
    // Strict same-origin: url.host includes the port (hostname:port), matched
    // against the exact Host header the upgrade request arrived on.
    if (allowSameOrigin && requestHost && url.host === requestHost) return true;
    return false;
  } catch {
    return false;
  }
}

// ── Control channel token authentication ───────────────────
// RFC 6455 WebSocket has no built-in authentication. The token is carried in
// Sec-WebSocket-Protocol (subprotocol), the only header a browser WebSocket can attach to
// the handshake. Clients connect with `new WebSocket(url, ['ai-bridge-auth', token])`, so the
// header becomes a comma-separated list of the form `ai-bridge-auth, <token>`. A query string
// (`?token=`) is not used because it can leak via logs, history and Referer (standard hardening).
export const AUTH_SUBPROTOCOL = 'ai-bridge-auth';

// /internal/* HTTP POST pushes (editor context/selection) are loopback-only, but as defense
// in depth they require the same token. A custom header is used — to avoid confusion with
// Claude's own authentication (Authorization) and to leave proxies no reason to touch Authorization.
//
// IMPORTANT: this header carries the AUTH/bearer token (the per-launch auth
// token), NOT a CSRF token. It is a secret credential that authenticates the
// caller — treat it as such (never log it, compare it constant-time). Do not
// mistake it for a CSRF/double-submit cookie token or handle it more loosely.
export const HTTP_AUTH_HEADER = 'x-ai-bridge-token';

// Header that carries the pairing code for POST /pair (alternative: JSON body { code }). The
// remote device has no token yet (chicken-and-egg), so this endpoint is reachable without one;
// the pairing code itself is the credential. Node normalizes header names to lowercase.
export const PAIR_CODE_HEADER = 'x-ai-bridge-pair-code';

/** Constant-time token compare that never throws on length mismatch. */
function timingSafeTokenEqual(provided: string | undefined, expected: string): boolean {
  if (!provided) return false;
  const a = Buffer.from(provided);
  const b = Buffer.from(expected);
  // timingSafeEqual throws on differing lengths — guard first. The early length
  // check is not itself constant-time, but token length is not secret.
  if (a.length !== b.length) return false;
  return timingSafeEqual(a, b);
}

/**
 * Extract the auth token from a Sec-WebSocket-Protocol header value.
 *
 * The header is a comma-separated list; a valid request pairs the `ai-bridge-auth`
 * marker with the secret token, e.g. `"ai-bridge-auth, <token>"`. Returns the token
 * paired with the marker, or undefined when the marker or token is absent.
 */
export function extractAuthToken(protocolHeader: string | undefined): string | undefined {
  if (!protocolHeader) return undefined;
  const parts = protocolHeader
    .split(',')
    .map((p) => p.trim())
    .filter(Boolean);
  if (!parts.includes(AUTH_SUBPROTOCOL)) return undefined;
  const token = parts.find((p) => p !== AUTH_SUBPROTOCOL);
  return token || undefined;
}

/**
 * Validate the token carried in a Sec-WebSocket-Protocol header against the
 * expected per-launch token, using a constant-time comparison.
 */
export function validateAuthToken(
  protocolHeader: string | undefined,
  expected: string,
): boolean {
  return timingSafeTokenEqual(extractAuthToken(protocolHeader), expected);
}

/**
 * handleProtocols for the ws WebSocketServers: always negotiate back the
 * `ai-bridge-auth` marker (never the secret token), so the browser's
 * WebSocket.protocol resolves cleanly and the token is never reflected in the
 * handshake response. The token itself was already validated in the upgrade
 * handler before handleUpgrade runs.
 */
export function selectAuthSubprotocol(protocols: Set<string>): string | false {
  return protocols.has(AUTH_SUBPROTOCOL) ? AUTH_SUBPROTOCOL : false;
}

export type BridgeMap = Record<ClientEnv, Bridge>;

export type MessageHandler = (
  connectionId: string,
  message: IPCMessage,
  connections: ConnectionManager,
  bridge: Bridge,
  bridges: BridgeMap,
) => Promise<void> | void;

interface WebSocketServerHandle {
  connections: ConnectionManager;
  close: () => void;
  port: number;
  logWs?: LogWebSocketServer;
}

const MIME_TYPES: Record<string, string> = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.mjs': 'application/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.ico': 'image/x-icon',
  '.ttf': 'font/ttf',
  '.woff': 'font/woff',
  '.woff2': 'font/woff2',
  '.json': 'application/json; charset=utf-8',
};

/** Collect a request body into a string, capped to guard against unbounded input. */
const MAX_REQUEST_BODY_BYTES = 64 * 1024;

function readRequestBody(req: IncomingMessage): Promise<string> {
  return new Promise<string>((resolve, reject) => {
    const chunks: Buffer[] = [];
    let total = 0;
    req.on('data', (chunk: Buffer) => {
      total += chunk.length;
      if (total > MAX_REQUEST_BODY_BYTES) {
        reject(new Error('Request body too large'));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => resolve(Buffer.concat(chunks).toString('utf8')));
    req.on('error', reject);
  });
}

async function serveStaticFile(
  webviewDir: string,
  urlPath: string,
  res: ServerResponse,
): Promise<void> {
  // Strip querystring and hash before resolving the file path
  const cleanUrl = (urlPath ?? '/').split('?')[0].split('#')[0];
  const normalized = cleanUrl === '/' || !cleanUrl ? 'index.html' : cleanUrl.replace(/^\//, '');
  const filePath = resolve(webviewDir, normalized);

  // Prevent path traversal — resolved path must stay within webviewDir
  const resolvedWebviewDir = resolve(webviewDir);
  if (!filePath.startsWith(resolvedWebviewDir + sep) && filePath !== resolvedWebviewDir) {
    res.writeHead(403);
    res.end('Forbidden');
    return;
  }

  // Hashed bundle assets are content-addressed and safe to cache forever.
  // Anything else (index.html, SPA fallback) must revalidate so a plugin update
  // never leaves JCEF pinned to a stale bundle.
  const isHashedAsset = normalized.startsWith('assets/');
  const cacheControl = isHashedAsset
    ? 'public, max-age=31536000, immutable'
    : 'no-cache, must-revalidate';

  try {
    const data = await readFile(filePath);
    const ext = extname(filePath).toLowerCase();
    const contentType = MIME_TYPES[ext] ?? 'application/octet-stream';
    res.writeHead(200, {
      'Content-Type': contentType,
      'Cache-Control': cacheControl,
      'X-Content-Type-Options': 'nosniff',
      'X-Frame-Options': 'SAMEORIGIN',
    });
    res.end(data);
  } catch {
    // Only fall back to index.html for SPA navigation routes (no file extension)
    const ext = extname(normalized).toLowerCase();
    if (ext && ext !== '.html') {
      // Static asset not found → 404 (never serve index.html as JS/CSS)
      res.writeHead(404);
      res.end('Not found');
      return;
    }
    // SPA route fallback
    try {
      const indexData = await readFile(join(webviewDir, 'index.html'));
      res.writeHead(200, {
        'Content-Type': 'text/html; charset=utf-8',
        'Cache-Control': 'no-cache, must-revalidate',
        'X-Content-Type-Options': 'nosniff',
        'X-Frame-Options': 'SAMEORIGIN',
      });
      res.end(indexData);
    } catch {
      res.writeHead(404);
      res.end('Not found');
    }
  }
}

export function startWebSocketServer(
  port: number,
  host: string,
  bridges: BridgeMap,
  handleMessage: MessageHandler,
  webviewDir?: string,
  logWs?: LogWebSocketServer,
): Promise<WebSocketServerHandle> {
  return new Promise<WebSocketServerHandle>((resolve, reject) => {
    // Standalone backends boot with the keep-alive gate up, so the
    // idle-shutdown timer is never armed: the operator owns the process
    // lifetime (visible terminal, Ctrl+C → graceful shutdown). Nothing lowers
    // the gate in that mode — SET_KEEP_ALIVE only ever arrives from Kotlin,
    // and the parent watchdog is JetBrains-only. SESSION_CLEANUP is untouched.
    const connections = new ConnectionManager(!isJetBrainsMode);
    // Only relax Origin validation to strict same-origin when the operator
    // explicitly bound to a non-loopback address. Default loopback bind keeps
    // the historical allowlist-only behavior (DNS-rebinding stays closed).
    const allowSameOrigin = isNonLoopbackBind(host);

    // wss and connections are created only once. handleProtocols always pins the negotiated
    // subprotocol to the `ai-bridge-auth` marker — so even if a client sends them in a different
    // order, the secret token is never reflected in the handshake response.
    const wss = new WebSocketServer({ noServer: true, handleProtocols: selectAuthSubprotocol });
    const rpcWss = new WebSocketServer({ noServer: true, handleProtocols: selectAuthSubprotocol });

    // WebSocket connection handler — registered only once
    wss.on('connection', (ws: WebSocket, request: IncomingMessage) => {
      // Parse client environment + optional panelId from query: /ws?env=jetbrains&panelId=...
      const params = new URL(request.url ?? '/ws', 'http://localhost').searchParams;
      const envParam = params.get('env');
      const clientEnv = envParam === ClientEnv.JETBRAINS ? ClientEnv.JETBRAINS : ClientEnv.BROWSER;
      const panelId = params.get('panelId');

      // Origin was already validated during the upgrade; keep it on the record
      // so connection types (panel / tunnel / browser) can be told apart in
      // status reporting.
      const connectionId = connections.addConnection(
        ws,
        clientEnv,
        panelId,
        request.headers.origin ?? null,
      );
      console.error('[node-backend]', `Client connected: ${connectionId}`);

      // Send the connection-ready signal
      void connections.sendTo(connectionId, MessageType.BRIDGE_READY);

      const requestFlow = new WebSocketRequestFlow<IPCMessage>(
        ws,
        parsed => {
          const bridge = bridges[connections.getClientEnv(connectionId)];
          trackActivity(parsed.type);
          return handleMessage(connectionId, parsed, connections, bridge, bridges);
        },
        (err, parsed) => {
          console.error('[node-backend]', `Unhandled error in handleMessage (${parsed.type}):`, err);
          reportBackendError(err instanceof Error ? err : new Error(String(err)), {
            layer: 'handler',
            messageType: parsed.type,
          });
          // Same error-ACK contract as the dispatcher's unknown-type branch: a request that
          // threw must not leave the webview waiting for its timeout.
          if (parsed.requestId) {
            void connections.sendTo(connectionId, MessageType.ERROR, {
              requestId: parsed.requestId,
              error: err instanceof Error ? err.message : String(err),
            });
          }
        },
        parsed => [MessageType.SUBMIT_LOGIN_CODE, MessageType.TOOL_RESPONSE,
          MessageType.STOP_GENERATION, MessageType.STOP_SESSION,
          MessageType.SUBMIT_MCP_OAUTH_CALLBACK_URL, MessageType.CANCEL_MCP_SERVER_AUTHENTICATION,
        ].includes(parsed.type as MessageType),
        parsed => parsed.type === MessageType.LOGIN,
      );
      const stopSendPressure = connections.setSendPressureListener(connectionId, pressured => requestFlow.setPressure(pressured));
      connections.getConnectionSignal(connectionId).addEventListener('abort', () => requestFlow.dispose(), { once: true });

      ws.on('message', (data: Buffer) => {
        let parsed: IPCMessage;
        try {
          parsed = JSON.parse(data.toString()) as IPCMessage;
        } catch {
          console.error('[node-backend]', 'Failed to parse incoming message:', data.toString());
          return;
        }
        // Single activity entry point (mirrors reportBackendError below): every webview
        // request flows through here, so we record it as telemetry activity to keep the
        // Rybbit session alive for the real usage span. trackActivity excludes system
        // messages and gates on consent internally; it is fire-and-forget.
        // Single backend error boundary for the handler layer: any handler that throws
        // (or rejects) flows here, and reportBackendError is the ONLY place that reports it.
        // Individual handlers must NOT call trackError themselves — they rethrow to here.
        requestFlow.receive(parsed);
      });

      ws.on('close', () => {
        stopSendPressure();
        requestFlow.dispose();
        console.error('[node-backend]', `Client disconnected: ${connectionId}`);
        // An interactive `claude auth login` waiting on stdin won't exit on its
        // own once the webview is gone — kill it so it can't linger as a zombie.
        cancelLogin(connectionId);
        // Same for an MCP server sign-in running in a PTY: it belongs to this tab.
        cancelAllMcpLogins(connectionId);
        // Same reasoning for dictation: the transcription socket is ours, not
        // the webview's, so a closed tab would leave it open and billing.
        releaseDictation(connectionId);
        // And for background-task output watchers: fs.watch handles are ours
        // too, so a closed tab must not leave them running forever.
        unwatchAllForConnection(connectionId);
        connections.removeConnection(connectionId);
      });
    });

    const httpServer: Server = createServer(
      async (req: IncomingMessage, res: ServerResponse) => {
        const urlPath = (req.url ?? '/').split('?')[0];

        // /version is a harmless read used as a port-readiness/health probe by the
        // bootstrap (Kotlin/foreground.sh) BEFORE any token is available. Leave it
        // UNAUTHENTICATED so readiness probes keep working; it exposes no secrets
        // and mutates nothing.
        if (urlPath === '/version') {
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ version: getPluginVersion(), appId: APP_ID, appName: APP_NAME, vendor: APP_VENDOR }));
          return;
        }

        // POST /pair — short-lived one-time pairing exchange for the Remote-Control
        // tunnel. The remote device has NO auth token yet; the single-use pairing
        // code (delivered out-of-band via the QR the operator shows) IS its
        // credential, so this endpoint is intentionally reachable WITHOUT the auth
        // token. A valid, unexpired, unconsumed code → 200 { token }; invalid or
        // expired → 401; rate-limited/locked → 429.
        //
        // Design choice (documented): returning the token to anyone holding a live
        // code IS the intended handshake. The protection is the code's 192-bit
        // entropy + short TTL + single-use + lockout, NOT URL/endpoint secrecy.
        // The route is always-on and gated purely on "is there a live issued
        // code": with no code issued (tunnel off) every attempt fails as 'invalid'.
        // The code and token are never logged.
        if (req.method === 'POST' && urlPath === '/pair') {
          const headerCode = req.headers[PAIR_CODE_HEADER];
          let code = Array.isArray(headerCode) ? headerCode[0] : headerCode;
          if (!code) {
            try {
              const rawBody = await readRequestBody(req);
              if (rawBody) {
                const parsed = JSON.parse(rawBody) as { code?: unknown };
                if (typeof parsed.code === 'string') code = parsed.code;
              }
            } catch {
              // Missing/invalid body → treated as an invalid code below.
            }
          }
          const result = tunnelPairing.redeem(code ?? '');
          if (result.ok) {
            res.writeHead(200, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ token: result.token }));
          } else if (result.reason === 'locked') {
            console.error('[node-backend]', 'Pairing attempt rejected: rate-limited (locked)');
            res.writeHead(429, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ error: 'Too many attempts' }));
          } else {
            console.error('[node-backend]', `Pairing attempt rejected: ${result.reason}`);
            res.writeHead(401, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ error: 'Invalid or expired pairing code' }));
          }
          return;
        }

        // /internal/* are loopback-only IDE→backend mutation pushes. Defense-in-depth:
        // require the per-launch token via the `x-ai-bridge-token` HTTP header (Bearer-style
        // custom header — chosen over Authorization to avoid clashing with Claude's own
        // auth and proxy rewrites). Missing/invalid → 401. Static file serving and
        // /version stay unauthenticated (webview bootstrap must load before it has a token).
        // Kotlin's editor-context and ide-selection POSTs send this header
        // (SendSelectionToClaudeAction, IdeSelectionDispatcher).
        if (urlPath.startsWith('/internal/')) {
          const httpToken = req.headers[HTTP_AUTH_HEADER];
          const provided = Array.isArray(httpToken) ? httpToken[0] : httpToken;
          if (!timingSafeTokenEqual(provided, authToken)) {
            console.error('[node-backend]', `Rejected ${req.method} ${urlPath}: missing or invalid auth token`);
            res.writeHead(401, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ error: 'Unauthorized' }));
            return;
          }
        }

        // Runtime status snapshot for the IDE status-bar card (and the future
        // exit-confirm modal): keep-alive gate, connection counts by type,
        // session/streaming counts. Read-only, no secrets. Sits after the
        // /internal/* auth guard above, so it too requires the per-launch token.
        if (req.method === 'GET' && urlPath === '/internal/status') {
          const result = handleStatusRequest(connections);
          res.writeHead(result.status, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify(result.body));
          return;
        }

        // IDE status-bar card "Open in browser" → mint a fresh single-use local
        // pairing code. The system browser (separate storage partition from JCEF)
        // has no auth token, so the card embeds this code as `?pair=<code>` in the
        // loopback URL; the browser redeems it at POST /pair for the real token.
        // Same code source as the ISSUE_LOCAL_PAIRING WS handler (webview path).
        // Sits behind the /internal/* token gate above. The code is NEVER logged.
        if (req.method === 'GET' && urlPath === '/internal/local-pair') {
          const code = issueLocalPairCode();
          res.writeHead(200, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ code }));
          return;
        }

        // IDE → backend editor selection push. Kotlin POSTs the active editor
        // selection here (loopback only); we route it to the webview as
        // EDITOR_CONTEXT, buffering it if no webview is connected yet.
        if (req.method === 'POST' && urlPath === '/internal/editor-context') {
          let rawBody: string;
          try {
            rawBody = await readRequestBody(req);
          } catch {
            res.writeHead(400, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ error: 'Failed to read request body' }));
            return;
          }
          const result = handleEditorContextRequest(connections, rawBody);
          res.writeHead(result.status, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify(result.body));
          return;
        }

        // IDE → backend passive selection push. Kotlin POSTs the active editor
        // selection here (loopback only); we route it to the webview as
        // IDE_SELECTION. Unlike editor-context, no buffering: the next selection
        // event supersedes, so we drop the payload if no webview is connected.
        if (req.method === 'POST' && urlPath === '/internal/ide-selection') {
          let rawBody: string;
          try {
            rawBody = await readRequestBody(req);
          } catch {
            res.writeHead(400, { 'Content-Type': 'application/json' });
            res.end(JSON.stringify({ error: 'Failed to read request body' }));
            return;
          }
          const result = handleIdeSelectionRequest(connections, rawBody);
          res.writeHead(result.status, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify(result.body));
          return;
        }

        if (webviewDir) {
          await serveStaticFile(webviewDir, req.url ?? '/', res);
        } else {
          res.writeHead(404);
          res.end('Not found');
        }
      },
    );

    // WebSocket upgrades for /ws and /logs (Origin validation applied to all)
    httpServer.on('upgrade', (request, socket, head) => {
      const url = request.url;

      // Non-WebSocket upgrade guard (issue #191). Node routes EVERY request
      // carrying an `Upgrade` header to this handler, not just WebSocket
      // upgrades — e.g. h2c (HTTP/2 cleartext), which `java.net.http.HttpClient`
      // sends by default. Such requests have no Sec-WebSocket-Protocol token, so
      // they used to die on the token check below with a bare socket.destroy()
      // and no response. Reply 426 so the client sees an explicit status and can
      // fall back to HTTP/1.1 instead of the connection dying mid-read.
      const upgradeHeader = (request.headers.upgrade ?? '').toLowerCase();
      if (upgradeHeader !== 'websocket') {
        socket.write('HTTP/1.1 426 Upgrade Required\r\nConnection: close\r\n\r\n');
        socket.destroy();
        return;
      }

      // Origin validation — shared by /ws, /rpc and /logs. Origin is not authentication; it is
      // kept as a CSWSH-defense hardening layer (do not weaken it). The token below does the real authentication.
      const origin = request.headers.origin;
      if (!validateOrigin(origin, request.headers.host, allowSameOrigin)) {
        console.error('[node-backend]', `WebSocket connection rejected: disallowed origin "${origin}"`);
        socket.write('HTTP/1.1 403 Forbidden\r\n\r\n');
        socket.destroy();
        return;
      }

      // Token validation — shared by /ws, /rpc and /logs. Compares, in constant time, the token
      // paired with the `ai-bridge-auth` marker in the Sec-WebSocket-Protocol header. Missing/mismatched
      // → 401 and the socket is closed. The token value is never logged (only success/failure).
      // Every client attaches it: the webview (`authSubprotocols` in authToken.ts), its LogForwarder,
      // and Kotlin's RpcWebSocketClient.
      const protocolHeader = request.headers['sec-websocket-protocol'];
      if (!validateAuthToken(protocolHeader, authToken)) {
        console.error('[node-backend]', 'WebSocket connection rejected: missing or invalid auth token');
        socket.write('HTTP/1.1 401 Unauthorized\r\n\r\n');
        socket.destroy();
        return;
      }

      const urlPath = (url ?? '').split('?')[0];

      if (urlPath === '/ws') {
        wss.handleUpgrade(request, socket, head, (ws: WebSocket) => {
          wss.emit('connection', ws, request);
        });
      } else if (urlPath === '/rpc') {
        rpcWss.handleUpgrade(request, socket, head, (ws: WebSocket) => {
          // Only JetBrainsBridge has addRpcClient; the Bridge interface does not name it.
          const jetbrainsBridge = bridges[ClientEnv.JETBRAINS] as Bridge & { addRpcClient?: (rpc: WebSocket) => void };
          if (typeof jetbrainsBridge.addRpcClient === 'function') {
            jetbrainsBridge.addRpcClient(ws);
          }
        });
      } else if (urlPath === '/logs' && logWs) {
        logWs.handleUpgrade(request, socket, head);
      } else {
        socket.destroy();
      }
    });

    httpServer.on('error', (err: NodeJS.ErrnoException) => {
      reject(err);
    });

    httpServer.listen(port, host, () => {
      const addr = httpServer.address();
      const assignedPort = typeof addr === 'object' && addr !== null ? addr.port : port;
      console.error('[node-backend]', `WebSocket server listening on ${host}:${assignedPort}`);

      resolve({
        connections,
        port: assignedPort,
        logWs,
        close: () => {
          logWs?.close();
          rpcWss.close();
          wss.close();
          httpServer.close();
        },
      });
    });
  });
}
