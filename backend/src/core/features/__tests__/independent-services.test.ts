import { afterEach, describe, expect, it, vi } from 'vitest';
import { trackEvent, trackActivity, trackError, flushTelemetry } from '../telemetry';

afterEach(() => { vi.unstubAllGlobals(); vi.unstubAllEnvs(); });

describe('no upstream service transport', () => {
  it('cannot revive upstream services with old endpoint/API-key environment variables or bypass-consent calls', async () => {
    const network = vi.fn(); vi.stubGlobal('fetch', network);
    vi.stubEnv('CCG_WWW_API_BASE', 'https://upstream.invalid/api');
    vi.stubEnv('_CCG_RYBBIT_API_KEY', 'old-secret');
    vi.stubEnv('AI_BRIDGE_ANNOUNCE_URL', 'https://upstream.invalid/announcements');
    trackEvent('startup', {}, { requireConsent: false }); trackActivity('LOGIN'); trackError(new Error('local failure'));
    await flushTelemetry();
    expect(network).not.toHaveBeenCalled();
  });
});
