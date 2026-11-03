import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { SecretRequestCard } from '../PermissionBanner/SecretRequestCard';
import { CommandApprovalExtras } from '../PermissionBanner/CommandApprovalExtras';
import type { PendingPermission } from '../../../hooks/usePendingPermissions';

const permission = (patch: Partial<PendingPermission> = {}): PendingPermission => ({
  runId: 'run-1',
  sessionId: 's1',
  controlRequestId: 'request-1',
  toolName: 'request_secret',
  toolUseId: 'call-1',
  input: { name: 'GITHUB_TOKEN', reason: 'To push the branch.' },
  nativePreview: { tool: 'request_secret', name: 'GITHUB_TOKEN', reason: 'To push the branch.' },
  riskLevel: 'low',
  description: '',
  ...patch,
});

const passwordInput = (container: HTMLElement) =>
  container.querySelector('input[type="password"]') as HTMLInputElement;

describe('SecretRequestCard', () => {
  it('masks the value, names the secret and sends the value once', () => {
    const onSubmit = vi.fn();
    const { container } = render(<SecretRequestCard permission={permission()} onSubmit={onSubmit} onDeny={vi.fn()} />);
    expect(screen.getByRole('heading')).toHaveTextContent('GITHUB_TOKEN');
    expect(screen.getByText('To push the branch.')).toBeInTheDocument();
    const input = passwordInput(container);
    expect(input).toHaveAttribute('autocomplete', 'off');
    expect(input).toHaveFocus();
    // Nothing to send yet.
    fireEvent.submit(input);
    expect(onSubmit).not.toHaveBeenCalled();
    fireEvent.change(input, { target: { value: 'tok-123' } });
    fireEvent.submit(input);
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith('tok-123');
    // The page does not keep it after sending.
    expect(input).toHaveValue('');
  });

  it('declines with Cancel and with Escape, and a digit typed into the box answers nothing', () => {
    const onDeny = vi.fn();
    const onSubmit = vi.fn();
    const { container } = render(<SecretRequestCard permission={permission()} onSubmit={onSubmit} onDeny={onDeny} />);
    fireEvent.keyDown(passwordInput(container), { key: '1' });
    expect(onDeny).not.toHaveBeenCalled();
    expect(onSubmit).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(onDeny).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(passwordInput(container), { key: 'Escape' });
    expect(onDeny).toHaveBeenCalledTimes(2);
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it('shows the core refusal', () => {
    render(<SecretRequestCard permission={permission({ error: 'This secret is too long.' })} onSubmit={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.getByRole('alert')).toHaveTextContent('This secret is too long.');
  });
});

describe('CommandApprovalExtras', () => {
  it('says why a full-access card asks, on a command and on any other card', () => {
    const { rerender, container } = render(<CommandApprovalExtras preview={{ command: 'cargo test', askReason: 'hook' }} networkAllowed={false} />);
    expect(container.querySelector('[data-ask-reason]')).toHaveTextContent(/hook/i);
    rerender(<CommandApprovalExtras preview={{ tool: 'edit_file', askReason: 'gitMetadata' }} networkAllowed={false} />);
    expect(container.querySelector('[data-ask-reason]')).toHaveTextContent(/\.git/);
    rerender(<CommandApprovalExtras preview={{ tool: 'edit_file', askReason: 'hardlinked' }} networkAllowed={false} />);
    expect(container.querySelector('[data-ask-reason]')).toHaveTextContent(/link/i);
  });

  it('renders nothing for a card with no reason, and ignores a reason it does not know', () => {
    const { container, rerender } = render(<CommandApprovalExtras preview={{ tool: 'edit_file' }} networkAllowed={false} />);
    expect(container).toBeEmptyDOMElement();
    rerender(<CommandApprovalExtras preview={{ tool: 'edit_file', askReason: 'unheard' }} networkAllowed={false} />);
    expect(container).toBeEmptyDOMElement();
  });

  it('names the variables a command receives a secret in', () => {
    const { container } = render(<CommandApprovalExtras preview={{ command: 'gh pr list', secretVariables: ['GITHUB_TOKEN'] }} networkAllowed={false} />);
    expect(container.querySelector('[data-secret-variables]')).toHaveTextContent('GITHUB_TOKEN');
  });
});
