import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { OPEN_TEAMS_EVENT } from '@/utils/openTeams';
import { TeamsRow } from '../TeamsRow';

afterEach(cleanup);

describe('TeamsRow', () => {
  it('is one sentence and a button that opens the Teams tab', async () => {
    const opened = vi.fn();
    window.addEventListener(OPEN_TEAMS_EVENT, opened);
    render(<TeamsRow />);
    expect(await screen.findByText(/on the Teams tab/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Open Teams' }));
    expect(opened).toHaveBeenCalledTimes(1);
    expect((opened.mock.calls[0][0] as CustomEvent).detail).toEqual({});
    window.removeEventListener(OPEN_TEAMS_EVENT, opened);
  });
});
