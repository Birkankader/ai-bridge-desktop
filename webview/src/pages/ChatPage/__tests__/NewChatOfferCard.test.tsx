import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { NewChatOfferCard } from '../PermissionBanner/NewChatOfferCard';
import type { PendingPermission } from '../../../hooks/usePendingPermissions';

const permission = (patch: Partial<PendingPermission> = {}): PendingPermission => ({
  runId: 'run-1',
  sessionId: 's1',
  controlRequestId: 'request-1',
  toolName: 'offer_new_chat',
  toolUseId: 'call-1',
  input: { title: 'Fix the login page' },
  nativePreview: { tool: 'offer_new_chat', title: 'Fix the login page', content: 'The login page loops.\nFix it.', attachments: 2 },
  riskLevel: 'low',
  description: '',
  ...patch,
});

describe('NewChatOfferCard', () => {
  it('shows what would move and moves it with the first answer', () => {
    const onMove = vi.fn();
    const onStay = vi.fn();
    const { container } = render(<NewChatOfferCard permission={permission()} onMove={onMove} onStay={onStay} />);
    expect(screen.getByRole('heading')).toHaveTextContent('Start this in a new chat?');
    expect(screen.getByText('Fix the login page')).toBeInTheDocument();
    expect(container.querySelector('blockquote')).toHaveTextContent('The login page loops. Fix it.');
    expect(screen.getByText('Attachments: 2')).toBeInTheDocument();
    // Each answer shows its number key, as on every approval card.
    expect(screen.getByRole('button', { name: '2 Continue here' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '1 New chat' }));
    expect(onMove).toHaveBeenCalledTimes(1);
    expect(onStay).not.toHaveBeenCalled();
  });

  it('keeps the message here with Continue here and with Escape', () => {
    const onMove = vi.fn();
    const onStay = vi.fn();
    render(<NewChatOfferCard permission={permission()} onMove={onMove} onStay={onStay} />);
    fireEvent.click(screen.getByRole('button', { name: /Continue here/ }));
    expect(onStay).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(screen.getByRole('button', { name: /New chat/ }), { key: 'Escape' });
    expect(onStay).toHaveBeenCalledTimes(2);
    expect(onMove).not.toHaveBeenCalled();
  });

  it('falls back to the call for its title, draws no quote without content and shows the core refusal', () => {
    const { container } = render(<NewChatOfferCard
      permission={permission({ nativePreview: undefined, error: 'This chat is not waiting for that answer.' })}
      onMove={vi.fn()}
      onStay={vi.fn()}
    />);
    expect(screen.getByText('Fix the login page')).toBeInTheDocument();
    expect(container.querySelector('[data-new-chat-offer]')).toBeNull();
    expect(screen.getByRole('alert')).toHaveTextContent('This chat is not waiting for that answer.');
  });
});
