import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { ThemeMode } from '../../types';
import { SettingKey } from '@/types/settings';

// ---------------------------------------------------------------------------
// useSettings mock — controls the theme value returned to useTheme
// ---------------------------------------------------------------------------

let currentTheme: ThemeMode = ThemeMode.SYSTEM;
const updateSettingMock = vi.fn();

vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({
    settings: {
      [SettingKey.THEME]: currentTheme,
    },
    updateSetting: updateSettingMock,
  }),
}));

// Imported AFTER vi.mock so the mock is wired up first.
import { useTheme } from '../useTheme';

// ---------------------------------------------------------------------------
// matchMedia mock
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
      addListener: () => { /* legacy */ },
      removeListener: () => { /* legacy */ },
      dispatchEvent: () => false,
    }),
  });
}

// ---------------------------------------------------------------------------
// Setup / teardown
// ---------------------------------------------------------------------------

beforeEach(() => {
  vi.clearAllMocks();
  currentTheme = ThemeMode.SYSTEM;
  installMatchMediaMock(false);
});

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

describe('useTheme — SYSTEM mode', () => {
  it('uses matchMedia (dark)', () => {
    installMatchMediaMock(true);
    currentTheme = ThemeMode.SYSTEM;

    const { result } = renderHook(() => useTheme());
    expect(result.current.isDark).toBe(true);
  });

  it('uses matchMedia (light)', () => {
    installMatchMediaMock(false);
    currentTheme = ThemeMode.SYSTEM;

    const { result } = renderHook(() => useTheme());
    expect(result.current.isDark).toBe(false);
  });

  it('follows the OS when its scheme changes', () => {
    installMatchMediaMock(false);
    currentTheme = ThemeMode.SYSTEM;

    const { result } = renderHook(() => useTheme());
    expect(result.current.isDark).toBe(false);

    act(() => {
      matchMediaState.listeners.forEach(listener => listener({ matches: true } as MediaQueryListEvent));
    });

    expect(result.current.isDark).toBe(true);
  });
});

describe('useTheme — explicit modes', () => {
  it('DARK is dark regardless of the OS', () => {
    installMatchMediaMock(false);
    currentTheme = ThemeMode.DARK;

    const { result } = renderHook(() => useTheme());
    expect(result.current.isDark).toBe(true);
  });

  it('LIGHT is not dark regardless of the OS', () => {
    installMatchMediaMock(true);
    currentTheme = ThemeMode.LIGHT;

    const { result } = renderHook(() => useTheme());
    expect(result.current.isDark).toBe(false);
  });
});
