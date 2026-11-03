// webview/src/api/bridge/remoteSession.ts

/**
 * What a page on a paired device keeps for itself: its key, the name of its connection, and how it got
 * the key. The server side is `desktop/src-tauri/src/remote`.
 *
 * The key stays on this device (localStorage: it survives the browser closing, as a login does) and
 * travels only in a header or in the WebSocket's subprotocol list, never in a URL. The connection's
 * name lasts as long as the tab (sessionStorage), so that a tab coming back from sleep finds the chat it
 * left, and a second tab has a connection of its own.
 */

export const REMOTE_AUTH_SUBPROTOCOL = 'ai-bridge-auth';
export const REMOTE_TOKEN_HEADER = 'x-ai-bridge-token';

const TOKEN_KEY = 'ai-bridge-remote-token';
const CLIENT_KEY = 'ai-bridge-remote-client';

// A private window may refuse storage: the page then works until it is reloaded.
const memory = new Map<string, string>();

function read(storage: () => Storage, key: string): string | null {
  try {
    return storage().getItem(key) ?? memory.get(key) ?? null;
  } catch {
    return memory.get(key) ?? null;
  }
}

function write(storage: () => Storage, key: string, value: string | null): void {
  if (value === null) memory.delete(key);
  else memory.set(key, value);
  try {
    if (value === null) storage().removeItem(key);
    else storage().setItem(key, value);
  } catch {
    // Kept in memory above.
  }
}

const local = () => window.localStorage;
const session = () => window.sessionStorage;

export const readRemoteToken = (): string | null => read(local, TOKEN_KEY);
export const saveRemoteToken = (token: string): void => write(local, TOKEN_KEY, token);
export const clearRemoteToken = (): void => write(local, TOKEN_KEY, null);

function randomHex(bytes: number): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(bytes)), (b) => b.toString(16).padStart(2, '0')).join('');
}

/** The name of this tab's connection. Not a secret: the server binds it to the device that first used it. */
export function remoteClientId(): string {
  const existing = read(session, CLIENT_KEY);
  if (existing) return existing;
  const minted = randomHex(16);
  write(session, CLIENT_KEY, minted);
  return minted;
}

/** Another tab holds this name (a duplicated tab copies it): the next call mints a new one. */
export const forgetRemoteClientId = (): void => write(session, CLIENT_KEY, null);

/**
 * `crypto.randomUUID` exists only in a secure context, and a page on `http://<address>` is not one. The
 * UI calls it for request and element ids, none of them secrets, and `getRandomValues` is available.
 */
export function installRandomUuid(): void {
  if (typeof crypto.randomUUID === 'function') return;
  const uuid = () => {
    const hex = randomHex(16);
    const variant = ((parseInt(hex[16], 16) & 0x3) | 0x8).toString(16);
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-4${hex.slice(13, 16)}-${variant}${hex.slice(17, 20)}-${hex.slice(20)}`;
  };
  Object.defineProperty(crypto, 'randomUUID', { value: uuid, configurable: true });
}

/** How this device appears in the computer's list of paired devices. */
export function remoteDeviceName(userAgent: string): string {
  if (/iphone/i.test(userAgent)) return 'iPhone';
  if (/ipad/i.test(userAgent)) return 'iPad';
  if (/android/i.test(userAgent)) return 'Android';
  if (/windows/i.test(userAgent)) return 'Windows';
  if (/macintosh|mac os/i.test(userAgent)) return 'Mac';
  if (/linux/i.test(userAgent)) return 'Linux';
  return 'Browser';
}

/** Why a code was refused, as the server says it. `network` is that the server could not be reached. */
export type PairingRefusal = {
  error: 'no-code' | 'expired' | 'wrong' | 'used-up' | 'wait' | 'unsaved' | 'network' | 'unknown';
  attemptsLeft?: number;
  retryAfterMs?: number;
};

/** Exchange the one-time code for a key, and keep the key. Returns why not, or null when it worked. */
export async function pairDevice(code: string, name: string): Promise<PairingRefusal | null> {
  let response: Response;
  try {
    response = await fetch('/remote/pair', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ code, name }),
    });
  } catch {
    return { error: 'network' };
  }
  const body = (await response.json().catch(() => null)) as (Partial<PairingRefusal> & { token?: string }) | null;
  if (response.ok && body?.token) {
    saveRemoteToken(body.token);
    return null;
  }
  return {
    error: body?.error ?? 'unknown',
    attemptsLeft: body?.attemptsLeft,
    retryAfterMs: body?.retryAfterMs,
  };
}

/** Whether this device's key still works: `ok`, `refused` (forget it), or `unreachable`. */
export async function checkRemoteToken(token: string): Promise<'ok' | 'refused' | 'unreachable'> {
  try {
    const response = await fetch('/remote/check', {
      headers: { [REMOTE_TOKEN_HEADER]: token },
      cache: 'no-store',
    });
    if (response.ok) return 'ok';
    return response.status === 401 ? 'refused' : 'unreachable';
  } catch {
    return 'unreachable';
  }
}
