import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, render, screen } from '@testing-library/react';
import { i18n } from '@/i18n';
import { MessageType } from '@/shared';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send }) }));
import { UserEnvironment } from '..';

describe('User Env settings badge', () => {
  afterEach(async () => {
    await act(() => i18n.changeLanguage('en'));
  });

  it('is a translated label, not a hard-coded string', async () => {
    send.mockImplementation(async (type: string) => (
      type === MessageType.GET_WINDOWS_USER_ENV ? { status: 'ok', supported: true, values: {} } : { status: 'ok' }
    ));

    await act(async () => { render(<UserEnvironment />); });
    expect(screen.getByText('Windows · User Env.')).toBeInTheDocument();

    // The Turkish catalog keeps this label in English, so it cannot tell a hard-coded string from a
    // translated one. i18next's `cimode` renders the key itself, which only a translated label shows.
    await act(() => i18n.changeLanguage('cimode'));
    expect(screen.queryByText('Windows · User Env.')).not.toBeInTheDocument();
    expect(screen.getByText('connection.windowsUserEnv')).toBeInTheDocument();
  });
});
