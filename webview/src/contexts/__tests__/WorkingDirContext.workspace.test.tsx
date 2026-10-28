import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';

const bridge = vi.hoisted(() => ({ send: vi.fn(), subscribe: vi.fn() }));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ isConnected: true, send: bridge.send, subscribe: bridge.subscribe }),
}));
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => ({ setWorkingDir: vi.fn() }) }));

import { WorkingDirProvider, useWorkingDir } from '../WorkingDirContext';

function Probe() {
  const { workingDirectory, workspaceId } = useWorkingDir();
  return (
    <>
      <span data-testid="dir">{workingDirectory ?? 'null'}</span>
      <span data-testid="workspace">{workspaceId ?? 'null'}</span>
    </>
  );
}

function renderAt(entry: string) {
  window.history.pushState({}, '', entry);
  return render(
    <MemoryRouter initialEntries={[entry]}>
      <WorkingDirProvider><Probe /></WorkingDirProvider>
    </MemoryRouter>,
  );
}

beforeEach(() => {
  bridge.send.mockReset().mockResolvedValue({ status: 'ok' });
  bridge.subscribe.mockReset().mockReturnValue(vi.fn());
});
afterEach(() => {
  cleanup();
  window.history.pushState({}, '', '/');
});

describe('WorkingDirProvider - the workspace this window works in', () => {
  it('reads it from the workspace parameter next to the working directory', () => {
    renderAt('/sessions/new?workingDir=%2Fa%2Fmain&workspace=w1');
    expect(screen.getByTestId('dir').textContent).toBe('/a/main');
    expect(screen.getByTestId('workspace').textContent).toBe('w1');
  });

  it('is null in a plain project window', () => {
    renderAt('/sessions/new?workingDir=%2Fa%2Fmain');
    expect(screen.getByTestId('workspace').textContent).toBe('null');
  });

  it('is null where there is no project, whatever the URL says', () => {
    renderAt('/?workspace=w1');
    expect(screen.getByTestId('workspace').textContent).toBe('null');
  });
});
