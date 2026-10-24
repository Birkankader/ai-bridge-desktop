import { describe, it, expect, afterEach } from 'vitest';
import { act, render, screen } from '@testing-library/react';
import { i18n } from '@/i18n';
import { McpServerStatus } from '@/shared';
import { McpStatusBadge } from '../McpStatusBadge';

const LABELS: Array<[McpServerStatus, string]> = [
  [McpServerStatus.CONNECTED, 'Connected'],
  [McpServerStatus.FAILED, 'Failed'],
  [McpServerStatus.NEEDS_AUTH, 'Needs Auth'],
  [McpServerStatus.PENDING, 'Connecting…'],
  [McpServerStatus.DISABLED, 'Disabled'],
];

describe('McpStatusBadge', () => {
  afterEach(async () => {
    await act(() => i18n.changeLanguage('en'));
  });

  it.each(LABELS)('shows the translated label for %s', (status, label) => {
    const { container } = render(<McpStatusBadge status={status} />);

    expect(screen.getByText(label)).toBeInTheDocument();
    expect(container.querySelector('[data-status]')).toHaveAttribute('data-status', status);
  });

  it('shows an unknown status as it came', () => {
    render(<McpStatusBadge status="starting-up" />);

    expect(screen.getByText('starting-up')).toBeInTheDocument();
  });

  it('follows the interface language', async () => {
    await act(() => i18n.changeLanguage('tr'));
    render(<McpStatusBadge status={McpServerStatus.CONNECTED} />);

    expect(screen.queryByText('Connected')).not.toBeInTheDocument();
    expect(screen.getByText(i18n.t('common:mcpModal.status.connected', { lng: 'tr' }))).toBeInTheDocument();
  });

  it('re-renders in the new language without a remount', async () => {
    render(<McpStatusBadge status={McpServerStatus.FAILED} />);
    expect(screen.getByText('Failed')).toBeInTheDocument();

    await act(() => i18n.changeLanguage('tr'));

    expect(screen.queryByText('Failed')).not.toBeInTheDocument();
  });
});
