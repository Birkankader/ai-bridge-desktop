import { afterEach, describe, expect, it } from 'vitest';
import { act, cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { openTeams } from '@/utils/openTeams';
import { useTeamsNavigation } from '../useTeamsNavigation';

afterEach(cleanup);

function Probe() {
  useTeamsNavigation();
  const { pathname, state } = useLocation();
  return <><p data-testid="where">{pathname}</p><p data-testid="state">{JSON.stringify(state)}</p></>;
}

describe('useTeamsNavigation', () => {
  it('turns openTeams() into a move to the Teams page, or to one team', () => {
    render(<MemoryRouter initialEntries={['/sessions/new?workingDir=C%3A%5Cwork']}><Probe /></MemoryRouter>);
    act(() => openTeams());
    expect(screen.getByTestId('where')).toHaveTextContent('/teams');
    act(() => openTeams({ teamId: 'team 1' }));
    expect(screen.getByTestId('where')).toHaveTextContent('/teams/team%201');
  });

  it('opens the Agents tab, one agent, a new agent, the Skills tab and one skill', () => {
    render(<MemoryRouter initialEntries={['/sessions/new?workingDir=C%3A%5Cwork']}><Probe /></MemoryRouter>);
    act(() => openTeams({ tab: 'agents' }));
    expect(screen.getByTestId('where').textContent).toBe('/agents');
    expect(screen.getByTestId('state').textContent).toBe('null');
    act(() => openTeams({ tab: 'agents', agent: 'gis reviewer' }));
    expect(screen.getByTestId('where').textContent).toBe('/agents/gis%20reviewer');
    // A new agent is the list path with a state, since "new" is itself a valid agent name.
    act(() => openTeams({ tab: 'agents', newAgent: true }));
    expect(screen.getByTestId('where').textContent).toBe('/agents');
    expect(screen.getByTestId('state').textContent).toBe('{"newAgent":true}');
    act(() => openTeams({ tab: 'skills' }));
    expect(screen.getByTestId('where').textContent).toBe('/skills');
    act(() => openTeams({ tab: 'skills', skill: 'release' }));
    expect(screen.getByTestId('where').textContent).toBe('/skills/release');
    // A new skill the same way: "new" can be a skill's name too.
    act(() => openTeams({ tab: 'skills', newSkill: true }));
    expect(screen.getByTestId('where').textContent).toBe('/skills');
    expect(screen.getByTestId('state').textContent).toBe('{"newSkill":true}');
  });
});
