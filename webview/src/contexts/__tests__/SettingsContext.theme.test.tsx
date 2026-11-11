import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, act, waitFor, fireEvent } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { SettingsProvider, useSettings } from '../SettingsContext';
import { SettingKey, ThemeMode, UiDirection } from '@/types/settings';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';

// ---------------------------------------------------------------------------
// Bridge / WorkingDir mocks (minimal — enough for SettingsProvider to mount)
// ---------------------------------------------------------------------------

// Use a never-resolving send() so the theme effect runs against DEFAULT_SETTINGS
// (which is ThemeMode.SYSTEM) and is not overwritten by a bridge response.
let mockConnected = false;
const mockSend = vi.fn<(type: string, payload?: Record<string, unknown>) => Promise<unknown>>(() => new Promise(() => { /* never resolves */ }));
type PushHandler = (message: { payload?: Record<string, unknown> }) => void;
const subscribed = new Map<string, PushHandler>();
const mockSubscribe = vi.fn((type: string, handler: PushHandler) => {
  subscribed.set(type, handler);
  return () => { /* unsubscribe noop */ };
});

vi.mock('../BridgeContext', () => ({
  useBridgeContext: () => ({
    isConnected: mockConnected,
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

// ---------------------------------------------------------------------------
// matchMedia mock (jsdom does not provide this)
// ---------------------------------------------------------------------------

interface MatchMediaState {
  matches: boolean;
  listeners: Array<(e: MediaQueryListEvent) => void>;
}

const matchMediaState: MatchMediaState = {
  matches: false,
  listeners: [],
};

function installMatchMediaMock(initialMatches: boolean) {
  matchMediaState.matches = initialMatches;
  matchMediaState.listeners = [];
  Object.defineProperty(window, 'matchMedia', {
    configurable: true,
    writable: true,
    value: (query: string) => ({
      matches: matchMediaState.matches,
      media: query,
      onchange: null,
      addEventListener: (_event: string, listener: (e: MediaQueryListEvent) => void) => {
        matchMediaState.listeners.push(listener);
      },
      removeEventListener: (_event: string, listener: (e: MediaQueryListEvent) => void) => {
        matchMediaState.listeners = matchMediaState.listeners.filter(l => l !== listener);
      },
      addListener: () => { /* legacy, unused */ },
      removeListener: () => { /* legacy, unused */ },
      dispatchEvent: () => false,
    }),
  });
}

// ---------------------------------------------------------------------------
// Test harness — render SettingsProvider with a given initial theme.
// We pre-seed localStorage so the initial render uses the desired theme
// (SettingsProvider loads from localStorage immediately on mount).
// ---------------------------------------------------------------------------

const STORAGE_KEY = 'ai-bridge-settings';

function seedTheme(theme: ThemeMode) {
  try {
    localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify({ [SettingKey.THEME]: theme }),
    );
  } catch {
    // ignore
  }
}

function renderWithTheme(theme: ThemeMode) {
  seedTheme(theme);
  const client = createTestQueryClient();
  return render(
    <QueryClientProvider client={client}>
      <SettingsProvider>
        <div data-testid="child">child</div>
      </SettingsProvider>
    </QueryClientProvider>,
  );
}

function seedUiDirection(uiDirection: UiDirection) {
  try {
    localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify({ [SettingKey.UI_DIRECTION]: uiDirection }),
    );
  } catch {
    // ignore
  }
}

function renderWithDirection(uiDirection: UiDirection) {
  seedUiDirection(uiDirection);
  const client = createTestQueryClient();
  return render(
    <QueryClientProvider client={client}>
      <SettingsProvider>
        <div data-testid="child">child</div>
      </SettingsProvider>
    </QueryClientProvider>,
  );
}

// ---------------------------------------------------------------------------
// Setup / teardown
// ---------------------------------------------------------------------------

beforeEach(() => {
  mockConnected = false;
  mockSend.mockImplementation(() => new Promise(() => {}));
  vi.clearAllMocks();
  try {
    localStorage.clear();
  } catch {
    // ignore
  }
  document.documentElement.classList.remove('dark', 'modern-technical');
  document.documentElement.setAttribute('dir', 'ltr');
  installMatchMediaMock(false);
});

afterEach(() => {
  document.documentElement.classList.remove('dark', 'modern-technical');
  document.documentElement.setAttribute('dir', 'ltr');
});

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

describe('SettingsContext theme — SYSTEM mode', () => {
  it('uses matchMedia (prefers-color-scheme: dark) to resolve to dark', async () => {
    installMatchMediaMock(true);

    renderWithTheme(ThemeMode.SYSTEM);

    await waitFor(() => {
      expect(document.documentElement.classList.contains('dark')).toBe(true);
    });
  });

  it('uses matchMedia to resolve to light when OS prefers light', async () => {
    installMatchMediaMock(false);

    renderWithTheme(ThemeMode.SYSTEM);

    await waitFor(() => {
      expect(document.documentElement.classList.contains('dark')).toBe(false);
    });
  });
});

describe('SettingsContext theme — explicit modes', () => {
  it('DARK applies .dark even when the OS prefers light', async () => {
    installMatchMediaMock(false);

    renderWithTheme(ThemeMode.DARK);

    await waitFor(() => {
      expect(document.documentElement.classList.contains('dark')).toBe(true);
    });
  });

  it('LIGHT removes .dark even when the OS prefers dark', async () => {
    installMatchMediaMock(true);
    document.documentElement.classList.add('dark');

    renderWithTheme(ThemeMode.LIGHT);

    await waitFor(() => {
      expect(document.documentElement.classList.contains('dark')).toBe(false);
    });
  });
});

describe('SettingsContext uiDirection — <html dir> mirroring', () => {
  it('sets dir="rtl" on <html> when uiDirection is RTL', async () => {
    renderWithDirection(UiDirection.RTL);

    await waitFor(() => {
      expect(document.documentElement.getAttribute('dir')).toBe('rtl');
    });
  });

  it('sets dir="ltr" on <html> when uiDirection is LTR (default)', async () => {
    renderWithDirection(UiDirection.LTR);

    await waitFor(() => {
      expect(document.documentElement.getAttribute('dir')).toBe('ltr');
    });
  });
});

// Changing away from the new palette must clear its override class as well as
// restore the host subscription; a stale class would recolor every old theme.
describe('custom theme', () => {
  it.each([
    ['#102030', '16 32 48', true],
    ['#f0f1f2', '240 241 242', false],
  ])('restores %s from the cache and clears its tokens on exit', async (background, rgb, dark) => {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ theme: 'custom', customTheme: { background, accent: '#c080ea' } }));
    const view = render(<QueryClientProvider client={createTestQueryClient()}><SettingsProvider><div /></SettingsProvider></QueryClientProvider>);
    const root = document.documentElement;
    await waitFor(() => expect(root.style.getPropertyValue('--surface-base-rgb')).toBe(rgb));
    expect(root.style.getPropertyValue('--accent-primary-rgb')).toBe('192 128 234');
    expect(root.classList.contains('dark')).toBe(dark);
    view.unmount();
    expect(root.style.getPropertyValue('--accent-primary-rgb')).toBe('');
  });
});

describe('Modern Technical theme transitions', () => {
  it('uses dark rendering regardless of the OS and returns to the original palettes', async () => {
    installMatchMediaMock(false);
    seedTheme(ThemeMode.MODERN_TECHNICAL);
    mockConnected = true;
    let savedTheme = ThemeMode.MODERN_TECHNICAL;
    mockSend.mockImplementation(async (type, payload) => {
      if (type === 'SAVE_SETTINGS') {
        savedTheme = payload?.value as ThemeMode;
        // Like the backend: the merged view is broadcast before the save is acknowledged.
        subscribed.get('SETTINGS_CHANGED')?.({
          payload: { settings: { theme: savedTheme }, overrides: [], workingDir: '/test/workspace' },
        });
      }
      return { status: 'ok', settings: { theme: savedTheme }, overrides: [] };
    });
    function Picker() {
      const { updateSetting } = useSettings();
      return <>{Object.values(ThemeMode).map(theme => (
        <button key={theme} onClick={() => void updateSetting(SettingKey.THEME, theme)}>{theme}</button>
      ))}</>;
    }
    const view = render(<QueryClientProvider client={createTestQueryClient()}><SettingsProvider><Picker /></SettingsProvider></QueryClientProvider>);
    await waitFor(() => {
      expect(document.documentElement.classList.contains('modern-technical')).toBe(true);
      expect(document.documentElement.classList.contains('dark')).toBe(true);
    });
    for (const theme of [ThemeMode.LIGHT, ThemeMode.DARK, ThemeMode.SYSTEM]) {
      fireEvent.click(view.getByRole('button', { name: theme }));
      await waitFor(() => {
        expect(document.documentElement.classList.contains('modern-technical')).toBe(false);
        expect(document.documentElement.classList.contains('dark')).toBe(theme === ThemeMode.DARK);
        expect(JSON.parse(localStorage.getItem(STORAGE_KEY)!).theme).toBe(theme);
      });
    }
    // Back on SYSTEM, the OS decides again: it turning dark darkens the page.
    act(() => { matchMediaState.matches = true; matchMediaState.listeners.forEach(listener => listener({ matches: true } as MediaQueryListEvent)); });
    await waitFor(() => expect(document.documentElement.classList.contains('dark')).toBe(true));
  });
});
