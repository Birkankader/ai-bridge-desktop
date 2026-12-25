import { cleanup, render, screen, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const view = vi.hoisted(() => ({ ledger: false }));
vi.mock('@/hooks/useLedgerView', () => ({ useLedgerView: () => view.ledger }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send: vi.fn(), subscribe: () => () => {}, isConnected: true }) }));

import { TeamsHeader } from '../TeamsHeader';

const renderHeader = () => render(<MemoryRouter initialEntries={['/skills']}><TeamsHeader tab="skills" /></MemoryRouter>);

beforeEach(() => { view.ledger = false; });
afterEach(cleanup);

describe('the header of the subagents, the skills and the teams', () => {
  it('starts with the tab the rail opens, and marks the one that is open', () => {
    renderHeader();
    const tabs = within(screen.getByRole('navigation', { name: 'Subagents, skills and teams' })).getAllByRole('link');
    expect(tabs.map((tab) => tab.textContent)).toEqual(['Subagents', 'Skills', 'Teams']);
    expect(tabs.map((tab) => tab.getAttribute('aria-current'))).toEqual([null, 'page', null]);
    // The page's body names the open tab, so the row does not name the area a second time.
    expect(screen.queryByRole('heading')).toBeNull();
  });

  it("names the area as the rail's row does, in the Ledger view", () => {
    view.ledger = true;
    renderHeader();
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Subagents & skills');
  });
});
