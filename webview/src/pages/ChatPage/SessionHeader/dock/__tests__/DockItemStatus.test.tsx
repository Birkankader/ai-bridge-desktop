import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';
import { DockItemId } from '@/types/settings';

// Each mocked hook holds state, as the real ones do, and they hold a different
// number of states. A row that called them conditionally would break React's
// hook order as soon as the same row changed item.
vi.mock('@/contexts/ScheduledMessagesContext', async () => {
  const { useState } = await import('react');
  return {
    useScheduledMessages: () => {
      useState(0);
      return { reservations: [{}, {}] };
    },
  };
});
vi.mock('@/contexts/WorkflowStateContext', async () => {
  const { useState } = await import('react');
  return {
    useWorkflowState: () => {
      useState(0);
      useState(0);
      return { runningTasks: [{}, {}, {}] };
    },
  };
});
vi.mock('@/hooks', () => ({ useTunnelStatus: () => ({ tunnelEnabled: false }) }));

import { DockItemStatus } from '../DockItemStatus';

function Icon() {
  return <svg />;
}

describe('DockItemStatus', () => {
  it('keeps its hook order when the same row shows another item', () => {
    const { rerender } = render(<DockItemStatus id={DockItemId.SCHEDULED_MESSAGES} icon={Icon} labelKey="row" />);
    expect(screen.getByText('2')).toBeInTheDocument();

    rerender(<DockItemStatus id={DockItemId.BACKGROUND_TASKS} icon={Icon} labelKey="row" />);
    expect(screen.getByText('3')).toBeInTheDocument();

    rerender(<DockItemStatus id={DockItemId.TOKEN_BATTERY} icon={Icon} labelKey="row" />);
    expect(screen.queryByText('3')).toBeNull();
    expect(screen.getByText('row')).toBeInTheDocument();
  });
});
