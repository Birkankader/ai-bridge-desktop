import { afterEach, describe, expect, it } from 'vitest';
import { act, cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { openTeams } from '@/utils/openTeams';
import { useTeamsNavigation } from '../useTeamsNavigation';

afterEach(cleanup);

function Probe() {
  useTeamsNavigation();
  const { pathname } = useLocation();
  return <p data-testid="where">{pathname}</p>;
}

describe('useTeamsNavigation', () => {
  it('turns openTeams() into a move to the Teams page, or to one team', () => {
    render(<MemoryRouter initialEntries={['/sessions/new?workingDir=C%3A%5Cwork']}><Probe /></MemoryRouter>);
    act(() => openTeams());
    expect(screen.getByTestId('where')).toHaveTextContent('/teams');
    act(() => openTeams({ teamId: 'team 1' }));
    expect(screen.getByTestId('where')).toHaveTextContent('/teams/team%201');
  });
});
