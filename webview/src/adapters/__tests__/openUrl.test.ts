import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { JetBrainsAdapter } from '../JetBrainsAdapter';
import { BrowserAdapter } from '../BrowserAdapter';
import { urlOriginForLog } from '../logUrl';
import * as BridgeModule from '@/api/bridge/Bridge';
import { MessageType } from '@/shared';

// An MCP server's OAuth authorization URL goes through openUrl. The console is
// forwarded to the backend log files and kept in window.ccgLogs, and a log reader
// must not get the live `state`, PKCE `code_challenge` or the loopback port.
const AUTH_URL =
  'https://auth.example.com/authorize?response_type=code&client_id=aib&state=STATE_SECRET' +
  '&code_challenge=CHALLENGE_SECRET&redirect_uri=http%3A%2F%2Flocalhost%3A41234%2Fcallback';

function loggedText(spies: Array<ReturnType<typeof vi.spyOn>>): string {
  return JSON.stringify(spies.flatMap(spy => spy.mock.calls));
}

describe('openUrl logging', () => {
  let spies: Array<ReturnType<typeof vi.spyOn>>;

  beforeEach(() => {
    spies = (['log', 'info', 'warn', 'error', 'debug'] as const).map(level =>
      vi.spyOn(console, level).mockImplementation(() => {}),
    );
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('BrowserAdapter opens the full URL but logs only its origin', async () => {
    const open = vi.spyOn(window, 'open').mockReturnValue(null);
    await new BrowserAdapter().openUrl(AUTH_URL);

    expect(open).toHaveBeenCalledWith(AUTH_URL, '_blank', 'noopener,noreferrer');
    const logged = loggedText(spies);
    expect(logged).toContain('https://auth.example.com');
    expect(logged).not.toContain('STATE_SECRET');
    expect(logged).not.toContain('CHALLENGE_SECRET');
    expect(logged).not.toContain('41234');
  });

  it('JetBrainsAdapter sends the full URL but logs only its origin', async () => {
    const request = vi.fn().mockResolvedValue(undefined);
    vi.spyOn(BridgeModule, 'getBridge').mockReturnValue({ request } as unknown as ReturnType<typeof BridgeModule.getBridge>);
    await new JetBrainsAdapter().openUrl(AUTH_URL);

    expect(request).toHaveBeenCalledWith(MessageType.OPEN_URL, { url: AUTH_URL });
    const logged = loggedText(spies);
    expect(logged).toContain('https://auth.example.com');
    expect(logged).not.toContain('STATE_SECRET');
    expect(logged).not.toContain('CHALLENGE_SECRET');
    expect(logged).not.toContain('41234');
  });
});

describe('urlOriginForLog', () => {
  it('keeps the scheme, host and port and drops path, query and fragment', () => {
    expect(urlOriginForLog('https://auth.example.com:8443/a/b?state=s#frag')).toBe('https://auth.example.com:8443');
    expect(urlOriginForLog('http://localhost:33741/sessions/x?pair=abc')).toBe('http://localhost:33741');
  });

  it('never echoes input it cannot parse', () => {
    expect(urlOriginForLog('not a url?state=SECRET')).toBe('(invalid url)');
    expect(urlOriginForLog('')).toBe('(invalid url)');
  });

  it('reports an opaque origin as such instead of the raw text', () => {
    expect(urlOriginForLog('javascript:alert(1)?state=SECRET')).toBe('(invalid url)');
  });
});
