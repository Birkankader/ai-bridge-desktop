import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { OPEN_TEAMS_EVENT } from '@/utils/openTeams';
import { TeamTemplatesPanel } from '../TeamTemplatesPanel';

afterEach(cleanup);

describe('TeamTemplatesPanel', () => {
  it('is one sentence and a button that opens the Teams page', async () => {
    const opened = vi.fn();
    window.addEventListener(OPEN_TEAMS_EVENT, opened);
    render(<TeamTemplatesPanel />);
    expect(await screen.findByText(/on the Teams page/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Open Teams' }));
    expect(opened).toHaveBeenCalledTimes(1);
    expect((opened.mock.calls[0][0] as CustomEvent).detail).toEqual({});
    window.removeEventListener(OPEN_TEAMS_EVENT, opened);
  });
});
