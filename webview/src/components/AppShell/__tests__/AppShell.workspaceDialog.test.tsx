/**
 * The workspace dialog belongs to the shell: mounted once. Mounted twice it opened two stacked
 * dialogs (a doubled scrim, two focus traps, two `role=dialog` nodes for a screen reader), and the
 * one underneath ran its own effects, git-state requests included.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { act, render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';

vi.mock('../SessionRail', () => ({ SessionRail: () => <nav aria-label="rail" /> }));
vi.mock('../../ReviewSheet', () => ({ ReviewSheetHost: () => null }));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send: vi.fn().mockResolvedValue({}), subscribe: () => () => {}, isConnected: true }),
}));

// The dialog has its own suite; here it is one dialog node per mount, so mounts can be counted.
let dialogRequest: { mode: 'create'; mainProject: string | null } | null = null;
const closeDialog = vi.fn();
vi.mock('@/contexts/WorkspacesContext', () => ({
  useWorkspacesOrNull: () => ({ dialog: dialogRequest, closeDialog }),
}));
vi.mock('../../Workspaces/WorkspaceDialog', () => ({
  WorkspaceDialog: () => <div role="dialog" aria-label="workspace" />,
}));

import { AppShell } from '../AppShell';

function renderShell() {
  return render(
    <MemoryRouter initialEntries={['/sessions/new']}>
      <Routes>
        <Route element={<AppShell />}>
          <Route path="/sessions/new" element={<div>chat</div>} />
        </Route>
      </Routes>
    </MemoryRouter>,
  );
}

beforeEach(() => {
  localStorage.clear();
  dialogRequest = null;
  Object.defineProperty(window, 'matchMedia', {
    configurable: true,
    writable: true,
    value: () => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {}, addListener: () => {}, removeListener: () => {} }),
  });
});

describe('AppShell and the workspace dialog', () => {
  it('draws no dialog until one is asked for', () => {
    renderShell();
    expect(screen.queryAllByRole('dialog')).toHaveLength(0);
  });

  it('opens exactly one dialog when one is asked for', async () => {
    dialogRequest = { mode: 'create', mainProject: '/work/ai-bridge' };
    const { container } = renderShell();
    await screen.findAllByRole('dialog');
    // Everything that was going to mount has: a second host would have shown its dialog by now.
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 20)); });
    expect(screen.getAllByRole('dialog')).toHaveLength(1);
    expect(container.ownerDocument.querySelectorAll('[role=dialog]')).toHaveLength(1);
  });
});
