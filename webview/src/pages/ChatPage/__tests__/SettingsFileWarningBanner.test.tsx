import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen, waitFor } from '@testing-library/react';
import { i18n } from '@/i18n';
import type { SettingsFileProblem } from '@/contexts/SettingsContext';

const state = vi.hoisted(() => ({ problem: null as SettingsFileProblem | null }));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ settingsFileProblem: state.problem }),
}));

import { SettingsFileWarningBanner } from '../SettingsFileWarningBanner';

const PROBLEM: SettingsFileProblem = {
  filePath: 'C:\\Users\\u\\.ai-bridge\\settings.js',
  reason: 'Unexpected end of JSON input',
};

/** Load the chat catalog before rendering, so no async language update lands after the test. */
async function useLanguage(locale: string) {
  await i18n.changeLanguage(locale);
  await i18n.loadNamespaces('chat');
}

/** Render and flush the i18n subscription update react-i18next schedules on mount. */
async function renderBanner() {
  render(<SettingsFileWarningBanner />);
  await act(async () => {});
}

afterEach(async () => {
  // Unmount before switching language: a mounted component would take the
  // languageChanged update outside act().
  cleanup();
  state.problem = null;
  await i18n.changeLanguage('en');
});

describe('SettingsFileWarningBanner', () => {
  it('renders nothing while the file reads fine', async () => {
    await useLanguage('en');
    await renderBanner();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('shows the file path and the short reason', async () => {
    state.problem = PROBLEM;
    await useLanguage('en');
    await renderBanner();

    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('Your settings file could not be read'));
    const alert = screen.getByRole('alert');
    expect(alert.textContent).toContain(PROBLEM.filePath);
    expect(alert.textContent).toContain(PROBLEM.reason);
    expect(alert.textContent).toContain('will not overwrite this file');
  });

  it('keeps the path LTR in an RTL locale', async () => {
    state.problem = PROBLEM;
    await useLanguage('ar');
    await renderBanner();

    expect(screen.getByTestId('settings-file-path').getAttribute('dir')).toBe('ltr');
    expect(screen.getByRole('alert').textContent).toContain(PROBLEM.filePath);
  });
});
