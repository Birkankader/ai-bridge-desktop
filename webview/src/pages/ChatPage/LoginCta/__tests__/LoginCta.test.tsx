import { describe, expect, it, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { Route } from '@/router';
import { LoginCta } from '../index';
const open = vi.hoisted(() => vi.fn());
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: open }));

describe('API authentication recovery', () => {
  it('opens connection settings without requesting a Claude account login', () => {
    render(<LoginCta authFailedAt={Date.now()} />);
    fireEvent.click(screen.getByRole('button', { name: 'Connection settings' }));
    expect(open).toHaveBeenCalledWith(Route.SETTINGS_MODEL, { agent: 'claude' });
    expect(screen.queryByText(/sign in|re-sign/i)).not.toBeInTheDocument();
  });
});
