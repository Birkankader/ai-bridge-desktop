import { describe, it, expect, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { LoadedMessageDto } from '../../../../types';
import { LoadedMessageType, toInstance } from '../../../../dto/common';

vi.mock('../../LoginCta', () => ({
  LoginCta: () => <button data-testid="login-cta">Connection settings</button>,
}));

import { AuthErrorRenderer } from '../AuthErrorRenderer';

function authErrorMessage(overrides: Record<string, unknown> = {}): LoadedMessageDto {
  return toInstance(LoadedMessageDto, {
    type: LoadedMessageType.Assistant,
    message: {
      role: 'assistant',
      content: [{ type: 'text', text: 'Failed to authenticate. API Error: 401 Invalid authentication credentials' }],
    },
    isApiErrorMessage: true,
    apiErrorStatus: 401,
    error: 'authentication_failed',
    timestamp: '2026-08-29T10:00:00.000Z',
    ...overrides,
  });
}

describe('AuthErrorRenderer', () => {
  it('renders the error text', () => {
    render(<AuthErrorRenderer message={authErrorMessage()} />);
    expect(screen.getByText(/failed to authenticate/i)).toBeInTheDocument();
  });

  it('renders the inline login CTA', () => {
    render(<AuthErrorRenderer message={authErrorMessage()} />);
    expect(screen.getByTestId('login-cta')).toBeInTheDocument();
  });

  // The failure stands as the API reported it: the line once turned green when a
  // later `claude auth status` still claimed a revoked token was logged in.
  it('shows the red status dot', () => {
    const { container } = render(<AuthErrorRenderer message={authErrorMessage()} />);
    expect(container.querySelector('.text-state-error-fg')).not.toBeNull();
    expect(container.querySelector('.text-green-500')).toBeNull();
  });

  // Verbatim entry the CLI wrote to its JSONL transcript (session 4b4c26d7,
  // 2026-08-06), trimmed only of the unrelated `usage` block. Guards the fields
  // this renderer depends on against drift in the CLI's own output, which no
  // hand-written fixture would catch.
  it('renders a real CLI transcript entry', () => {
    const REAL_ENTRY = {
      parentUuid: '5e60f390-2ac3-4727-94bb-6eab2dff8165',
      isSidechain: false,
      type: LoadedMessageType.Assistant,
      uuid: '117b962d-2d73-4a1e-b5c4-407dd377adce',
      timestamp: '2026-08-06T03:22:19.029Z',
      message: {
        id: 'ee3f2acd-0960-441c-b237-acefd822d69b',
        model: '<synthetic>',
        role: 'assistant',
        stop_reason: 'stop_sequence',
        type: 'message',
        content: [{
          type: 'text',
          text: 'Failed to authenticate. API Error: 401 OAuth access token has expired. Re-authenticate to continue.',
        }],
      },
      error: 'authentication_failed',
      isApiErrorMessage: true,
      apiErrorStatus: 401,
    };
    const { container } = render(<AuthErrorRenderer message={toInstance(LoadedMessageDto, REAL_ENTRY)} />);
    expect(screen.getByText(/OAuth access token has expired/)).toBeInTheDocument();
    expect(container.querySelector('.text-state-error-fg')).not.toBeNull();
  });
});
