import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  checkRemoteToken,
  clearRemoteToken,
  installRandomUuid,
  pairDevice,
  readRemoteToken,
  remoteDeviceName,
} from '../remoteSession';

function answer(status: number, body: unknown) {
  return Promise.resolve(new Response(body === null ? null : JSON.stringify(body), { status }));
}

beforeEach(() => {
  clearRemoteToken();
});

afterEach(() => {
  vi.unstubAllGlobals();
  clearRemoteToken();
});

describe('pairDevice', () => {
  it('keeps the key it was given', async () => {
    const fetchMock = vi.fn(() => answer(200, { token: 'abc' }));
    vi.stubGlobal('fetch', fetchMock);
    await expect(pairDevice('AAAA-BBBB', 'iPhone')).resolves.toBeNull();
    expect(readRemoteToken()).toBe('abc');
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).toBe('/remote/pair');
    expect(JSON.parse(String(init.body))).toEqual({ code: 'AAAA-BBBB', name: 'iPhone' });
  });

  it('reports the refusal as the server says it, and keeps nothing', async () => {
    vi.stubGlobal('fetch', () => answer(401, { error: 'wrong', attemptsLeft: 3, retryAfterMs: 2000 }));
    await expect(pairDevice('X', 'n')).resolves.toEqual({ error: 'wrong', attemptsLeft: 3, retryAfterMs: 2000 });
    expect(readRemoteToken()).toBeNull();
  });

  it('tells an unreachable computer from a refusal', async () => {
    vi.stubGlobal('fetch', () => Promise.reject(new Error('offline')));
    await expect(pairDevice('X', 'n')).resolves.toEqual({ error: 'network' });
  });
});

describe('checkRemoteToken', () => {
  it('forgets only what the computer says it does not know', async () => {
    const statuses: Array<[number | 'throw', string]> = [
      [204, 'ok'],
      [401, 'refused'],
      [403, 'unreachable'],
      [500, 'unreachable'],
      ['throw', 'unreachable'],
    ];
    for (const [status, expected] of statuses) {
      vi.stubGlobal('fetch', () => (status === 'throw' ? Promise.reject(new Error('x')) : answer(status, null)));
      await expect(checkRemoteToken('k')).resolves.toBe(expected);
    }
  });

  it('sends the key in a header, not in the address', async () => {
    const fetchMock = vi.fn(() => answer(204, null));
    vi.stubGlobal('fetch', fetchMock);
    await checkRemoteToken('the-key');
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit];
    expect(url).not.toContain('the-key');
    expect(init.headers).toEqual({ 'x-ai-bridge-token': 'the-key' });
  });
});

describe('installRandomUuid', () => {
  it('fills in what a page on plain HTTP lacks, in the right shape', () => {
    const original = Object.getOwnPropertyDescriptor(crypto, 'randomUUID');
    Object.defineProperty(crypto, 'randomUUID', { value: undefined, configurable: true });
    installRandomUuid();
    expect(crypto.randomUUID()).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
    expect(crypto.randomUUID()).not.toBe(crypto.randomUUID());
    if (original) Object.defineProperty(crypto, 'randomUUID', original);
    else delete (crypto as unknown as Record<string, unknown>).randomUUID;
  });
});

describe('remoteDeviceName', () => {
  it('names the device from the browser', () => {
    expect(remoteDeviceName('Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)')).toBe('iPhone');
    expect(remoteDeviceName('Mozilla/5.0 (Linux; Android 14)')).toBe('Android');
    expect(remoteDeviceName('Mozilla/5.0 (Windows NT 10.0)')).toBe('Windows');
    expect(remoteDeviceName('something else')).toBe('Browser');
  });
});
