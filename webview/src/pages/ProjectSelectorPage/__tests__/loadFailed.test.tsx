import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, render, screen } from '@testing-library/react';
import { i18n } from '@/i18n';

// GET_PROJECTS rejects, so the page shows its load error. The real i18n is
// used (index.test.tsx stubs it), because the language switch is the point.
const send = vi.fn(() => Promise.reject(new Error('backend down')));
const subscribe = () => () => {};
vi.mock('@/contexts', () => ({
  useWorkingDir: () => ({ setWorkingDirectory: vi.fn() }),
}));
vi.mock('../../../contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send, isConnected: true, subscribe }),
}));

import { ProjectSelectorPage } from '../index';

afterEach(async () => {
  await act(() => i18n.changeLanguage('en'));
});

describe('ProjectSelectorPage load error', () => {
  it('follows a language switch', async () => {
    render(<ProjectSelectorPage />);
    const english = i18n.t('projectSelector:errors.loadFailed', { lng: 'en' });
    expect(await screen.findByText(english)).toBeInTheDocument();

    await act(() => i18n.changeLanguage('tr'));

    const turkish = i18n.t('projectSelector:errors.loadFailed', { lng: 'tr' });
    expect(turkish).not.toBe(english);
    expect(screen.getByText(turkish)).toBeInTheDocument();
  });
});
