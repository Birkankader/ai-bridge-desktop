import { describe, it, expect } from 'vitest';
import { tunnelErrorGuidance } from '../tunnelError';

describe('tunnelErrorGuidance', () => {
  it('cloudflared-missing → offers a manual install command and help link', () => {
    const g = tunnelErrorGuidance('cloudflared-missing');
    expect(g.manualInstallCommand).toBeTruthy();
    expect(g.helpUrl).toBeTruthy();
    expect(g.title).toMatch(/cloudflared/i);
  });

  it('tunnel-timeout → network-oriented guidance, no install command', () => {
    const g = tunnelErrorGuidance('tunnel-timeout');
    expect(g.manualInstallCommand).toBeUndefined();
    expect(g.detail).toMatch(/network|firewall|region/i);
  });

  it('tunnel-exited → suggests retrying, no install command', () => {
    const g = tunnelErrorGuidance('tunnel-exited');
    expect(g.manualInstallCommand).toBeUndefined();
    expect(g.detail).toMatch(/again/i);
  });

  it('unknown code → falls back to the raw backend message', () => {
    const g = tunnelErrorGuidance('unknown', 'raw backend message');
    expect(g.detail).toBe('raw backend message');
  });

  it('null code with no fallback → still returns a generic title and detail', () => {
    const g = tunnelErrorGuidance(null);
    expect(g.title).toBeTruthy();
    expect(g.detail).toBeTruthy();
  });
});

describe('tunnelErrorGuidance — request failures seen only by the webview', () => {
  it.each([
    ['status-failed', /read the tunnel status/i],
    ['stop-failed', /stop the tunnel/i],
    ['sleep-failed', /sleep prevention/i],
    ['pairing-failed', /pairing code/i],
  ] as const)('%s → translated title and detail, no install command', (code, title) => {
    const g = tunnelErrorGuidance(code);
    expect(g.title).toMatch(title);
    expect(g.detail).toBeTruthy();
    expect(g.manualInstallCommand).toBeUndefined();
    expect(g.helpUrl).toBeUndefined();
  });

  it.each(['status-failed', 'stop-failed', 'sleep-failed', 'pairing-failed'] as const)(
    '%s ignores the raw message (it is a transport error, not user text)',
    (code) => {
      const g = tunnelErrorGuidance(code, 'No bridge available');
      expect(g.detail).not.toContain('No bridge available');
      expect(g.title).not.toContain('No bridge available');
    },
  );
});
