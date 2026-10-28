/**
 * The review sheet belongs to the shell: mounted once, inside it, so it can dim
 * and inert everything the shell holds (the rail and the conversation).
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';

vi.mock('../SessionRail', () => ({ SessionRail: () => <nav aria-label="rail" /> }));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send: vi.fn().mockResolvedValue({}), subscribe: () => () => {}, isConnected: true }),
}));
// The sheet has its own suite; here it is a marker for where the shell puts it.
vi.mock('../../ReviewSheet', () => ({ ReviewSheetHost: () => <div data-testid="review-sheet-host" /> }));

import { AppShell } from '../AppShell';

beforeEach(() => {
  localStorage.clear();
  Object.defineProperty(window, 'matchMedia', {
    configurable: true,
    writable: true,
    value: () => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {}, addListener: () => {}, removeListener: () => {} }),
  });
});

describe('AppShell and the review sheet', () => {
  it('mounts the sheet host once, inside the shell', () => {
    const { container } = render(
      <MemoryRouter initialEntries={['/sessions/new']}>
        <Routes>
          <Route element={<AppShell />}>
            <Route path="/sessions/new" element={<div>chat</div>} />
          </Route>
        </Routes>
      </MemoryRouter>,
    );

    expect(screen.getAllByTestId('review-sheet-host')).toHaveLength(1);
    expect(container.querySelector('[data-app-shell] [data-testid="review-sheet-host"]')).not.toBeNull();
  });
});
