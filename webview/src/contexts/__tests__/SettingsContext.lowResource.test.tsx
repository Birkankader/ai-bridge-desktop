/**
 * Low resource mode reaches the infinite pulses (tool rows, workflow rows, the
 * session header) through a single class on <html>, which index.css keys off to
 * step them. None of those components read the setting, so if this effect stops
 * firing the pulses go back to repainting every frame with nothing else to catch it.
 */
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { SettingsProvider } from '../SettingsContext';
import { SettingKey } from '@/types/settings';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
// `?raw` rather than node:fs — see theme/__tests__/ideThemeSync.css.test.ts.
import css from '../../index.css?raw';

// A never-resolving send() keeps the seeded localStorage value in play instead
// of letting a bridge response overwrite it.
const mockSend = vi.fn(() => new Promise(() => { /* never resolves */ }));
const mockSubscribe = vi.fn(() => () => { /* unsubscribe noop */ });

vi.mock('../BridgeContext', () => ({
  useBridgeContext: () => ({
    isConnected: false,
    send: mockSend,
    subscribe: mockSubscribe,
  }),
}));

vi.mock('../WorkingDirContext', () => ({
  useWorkingDir: () => ({
    workingDirectory: '/test/workspace',
    setWorkingDirectory: vi.fn(),
  }),
}));

const STORAGE_KEY = 'ai-bridge-settings';

function renderWithLowResource(lowResource?: boolean) {
  if (lowResource !== undefined) {
    try {
      localStorage.setItem(
        STORAGE_KEY,
        JSON.stringify({ [SettingKey.LOW_RESOURCE_MODE]: lowResource }),
      );
    } catch {
      // ignore
    }
  }
  const client = createTestQueryClient();
  return render(
    <QueryClientProvider client={client}>
      <SettingsProvider>
        <div data-testid="child">child</div>
      </SettingsProvider>
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  try {
    localStorage.clear();
  } catch {
    // ignore
  }
  document.documentElement.classList.remove('low-resource');
});

afterEach(() => {
  document.documentElement.classList.remove('low-resource');
});

describe('SettingsContext — low resource class on <html>', () => {
  it('defaults to off, like useLowResourceMode', async () => {
    renderWithLowResource();
    await waitFor(() => {
      expect(document.documentElement.classList.contains('low-resource')).toBe(false);
    });
  });

  it('marks the document when the setting is on', async () => {
    renderWithLowResource(true);
    await waitFor(() => {
      expect(document.documentElement.classList.contains('low-resource')).toBe(true);
    });
  });

  it('clears the class when the setting is off', async () => {
    // toggle(), not add(): a one-way effect would keep pulses stepped until reload.
    document.documentElement.classList.add('low-resource');
    renderWithLowResource(false);
    await waitFor(() => {
      expect(document.documentElement.classList.contains('low-resource')).toBe(false);
    });
  });

  it('steps both pulse utilities in the stylesheet', () => {
    const start = css.indexOf('.low-resource .animate-pulse,');
    expect(start).toBeGreaterThan(-1);
    const rule = css.slice(start, css.indexOf('}', start));
    expect(rule).toContain('.low-resource .animate-pulse-subtle');
    expect(rule).toContain('animation-timing-function: steps(2, jump-none)');
  });
});
