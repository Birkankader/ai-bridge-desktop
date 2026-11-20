import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, waitFor } from '@testing-library/react';
import { I18nLocaleSync, UI_LANGUAGE_STORAGE_KEY } from '../I18nLocaleSync';

// ---------------------------------------------------------------------------
// SettingsContext mock — I18nLocaleSync only reads settings.uiLanguage (moved
// out of the native ClaudeSettings into the app settings store).
// ---------------------------------------------------------------------------

let mockUiLanguage: string | undefined;

vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({
    settings: { uiLanguage: mockUiLanguage },
  }),
}));

beforeEach(() => {
  mockUiLanguage = undefined;
  document.documentElement.lang = '';
  try {
    localStorage.clear();
  } catch {
    // ignore
  }
});

afterEach(() => {
  document.documentElement.lang = '';
});

describe('I18nLocaleSync — <html lang> sync', () => {
  it('sets <html lang> to the resolved locale (Turkish)', async () => {
    mockUiLanguage = 'turkish';
    render(<I18nLocaleSync />);

    await waitFor(() => {
      expect(document.documentElement.lang).toBe('tr');
    });
  });

  it('falls back to "en" for an interface language that is no longer offered', async () => {
    // A settings file saved while Korean or Persian was still an interface language.
    mockUiLanguage = 'persian';
    render(<I18nLocaleSync />);

    await waitFor(() => {
      expect(document.documentElement.lang).toBe('en');
    });
  });

  it('defaults <html lang> to "tr" when uiLanguage is unset', async () => {
    mockUiLanguage = undefined;
    render(<I18nLocaleSync />);

    await waitFor(() => {
      expect(document.documentElement.lang).toBe('tr');
    });
  });

  it('keeps English when the user chose it', async () => {
    mockUiLanguage = 'english';
    render(<I18nLocaleSync />);

    await waitFor(() => {
      expect(document.documentElement.lang).toBe('en');
    });
  });
});

describe('I18nLocaleSync — FOUC bootstrap cache (localStorage)', () => {
  it('caches uiLanguage under UI_LANGUAGE_STORAGE_KEY for the next boot', async () => {
    mockUiLanguage = 'turkish';
    render(<I18nLocaleSync />);

    await waitFor(() => {
      expect(localStorage.getItem(UI_LANGUAGE_STORAGE_KEY)).toBe('turkish');
    });
  });

  it('clears the cache when uiLanguage becomes unset', async () => {
    localStorage.setItem(UI_LANGUAGE_STORAGE_KEY, 'turkish');
    mockUiLanguage = undefined;
    render(<I18nLocaleSync />);

    await waitFor(() => {
      expect(localStorage.getItem(UI_LANGUAGE_STORAGE_KEY)).toBeNull();
    });
  });
});
