import { describe, it, expect, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { UsageSettings } from '../index';

const { refresh, useUsageReport } = vi.hoisted(() => ({ refresh: vi.fn().mockResolvedValue(undefined), useUsageReport: vi.fn() }));
vi.mock('@/hooks/queries/useUsageReport', () => ({ useUsageReport }));

function reportState() {
  return {
    data: { report: { periods: [{ label: 'This week', requests: 12, sessions: 2, insights: ['Official CLI insight'], breakdowns: [] }] } },
    isLoading: false, error: null, refresh,
  };
}

describe('independent usage settings', () => {
  it('shows the official Claude report and refreshes it without an installer or old usage meter', async () => {
    useUsageReport.mockReturnValue(reportState());
    render(<UsageSettings />);
    expect(screen.getByRole('heading', { name: 'Claude usage report' })).toBeInTheDocument();
    expect(screen.getByText(/former helper-based usage meters are unavailable/)).toBeInTheDocument();
    expect(screen.getByText('Official CLI insight')).toBeInTheDocument();
    expect(screen.queryByText(/npm install/)).toBeNull();
    expect(screen.queryByRole('link')).toBeNull();
    expect(useUsageReport).toHaveBeenCalledWith(true);
    fireEvent.click(screen.getByRole('button'));
    await waitFor(() => expect(refresh).toHaveBeenCalledOnce());
  });

  it('shows real provider errors without offering a third-party package', () => {
    useUsageReport.mockReturnValue({ ...reportState(), data: null, error: new Error('Claude authentication required') });
    render(<UsageSettings />);
    expect(screen.getByText('Claude authentication required')).toBeInTheDocument();
    expect(screen.queryByText(/npm install/)).toBeNull();
  });
});
