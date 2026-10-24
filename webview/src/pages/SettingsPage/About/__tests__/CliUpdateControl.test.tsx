import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { PackageManager, UpdateMode, type CliUpdateInfo } from '@/shared';

const mocks = vi.hoisted(() => ({
  info: null as CliUpdateInfo | null,
  updating: false,
  update: vi.fn(),
  toastSuccess: vi.fn(),
  toastError: vi.fn(),
}));

vi.mock('@/hooks/queries/useCliUpdate', () => ({
  useCliUpdate: () => ({ info: mocks.info, isLoading: false, updating: mocks.updating, update: mocks.update }),
}));
vi.mock('react-hot-toast', () => ({ default: { success: mocks.toastSuccess, error: mocks.toastError } }));

import { CliUpdateControl } from '../CliUpdateControl';

function makeInfo(overrides: Partial<CliUpdateInfo> = {}): CliUpdateInfo {
  return {
    cliVersion: '2.0.0',
    packageManager: PackageManager.UNKNOWN,
    updateMode: UpdateMode.SIMPLE,
    stable: '2.0.5',
    latest: '2.1.0',
    updatable: true,
    ...overrides,
  };
}

/** The "Update" button of the control itself (the confirm dialog has one of the same name). */
const controlButton = () => screen.getByRole('button', { name: /^Update/ });

async function confirmDialog() {
  return within(await screen.findByRole('dialog'));
}

beforeEach(() => {
  mocks.info = makeInfo();
  mocks.updating = false;
  mocks.update.mockReset().mockResolvedValue('2.1.0');
  mocks.toastSuccess.mockReset();
  mocks.toastError.mockReset();
});

afterEach(() => {
  cleanup();
});

describe('CliUpdateControl - what it shows', () => {
  it('renders nothing while the update info has not arrived', () => {
    mocks.info = null;

    const { container } = render(<CliUpdateControl />);

    expect(container).toBeEmptyDOMElement();
  });

  it('renders nothing for an install method that cannot be updated non-interactively', () => {
    mocks.info = makeInfo({ updateMode: UpdateMode.NONE });

    const { container } = render(<CliUpdateControl />);

    expect(container).toBeEmptyDOMElement();
  });

  it.each([
    ['the installed version is unknown', { cliVersion: null }],
    ['the latest release is unknown', { latest: null }],
  ])('renders nothing when %s', (_label, overrides) => {
    mocks.info = makeInfo(overrides);

    const { container } = render(<CliUpdateControl />);

    expect(container).toBeEmptyDOMElement();
  });

  it('says "Up to date" instead of offering an update when nothing newer exists', () => {
    mocks.info = makeInfo({ updatable: false, cliVersion: '2.1.0' });

    render(<CliUpdateControl />);

    expect(screen.getByText('Up to date')).toBeInTheDocument();
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
  });
});

describe('CliUpdateControl - simple install (one Update button)', () => {
  it('asks for confirmation first and does not update before it is given', async () => {
    render(<CliUpdateControl />);

    fireEvent.click(controlButton());

    const dialog = await confirmDialog();
    expect(dialog.getByText('Update Claude Code')).toBeInTheDocument();
    expect(dialog.getByText(/may interrupt running sessions/)).toBeInTheDocument();
    expect(mocks.update).not.toHaveBeenCalled();
  });

  it('updates to the channel\'s latest (no version) once confirmed, and toasts the new version', async () => {
    mocks.update.mockResolvedValue('2.1.0');
    render(<CliUpdateControl />);

    fireEvent.click(controlButton());
    fireEvent.click((await confirmDialog()).getByRole('button', { name: 'Update' }));

    await waitFor(() => expect(mocks.update).toHaveBeenCalledExactlyOnceWith(null));
    await waitFor(() => expect(mocks.toastSuccess).toHaveBeenCalledExactlyOnceWith('Claude Code v2.1.0 Updated'));
    expect(mocks.toastError).not.toHaveBeenCalled();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('falls back to the advertised latest version when the update does not report the new one', async () => {
    mocks.update.mockResolvedValue(null);
    render(<CliUpdateControl />);

    fireEvent.click(controlButton());
    fireEvent.click((await confirmDialog()).getByRole('button', { name: 'Update' }));

    await waitFor(() => expect(mocks.toastSuccess).toHaveBeenCalledExactlyOnceWith('Claude Code v2.1.0 Updated'));
  });

  it('does nothing when the confirmation is cancelled', async () => {
    render(<CliUpdateControl />);

    fireEvent.click(controlButton());
    fireEvent.click((await confirmDialog()).getByRole('button', { name: 'Cancel' }));

    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(mocks.update).not.toHaveBeenCalled();
    expect(mocks.toastSuccess).not.toHaveBeenCalled();
    expect(mocks.toastError).not.toHaveBeenCalled();
  });

  it('does nothing when the confirmation is dismissed with Escape', async () => {
    render(<CliUpdateControl />);

    fireEvent.click(controlButton());
    await confirmDialog();
    fireEvent.keyDown(window, { key: 'Escape' });

    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(mocks.update).not.toHaveBeenCalled();
  });

  it('shows the failure message from the backend in an error toast', async () => {
    mocks.update.mockRejectedValue(new Error('EACCES: permission denied'));
    render(<CliUpdateControl />);

    fireEvent.click(controlButton());
    fireEvent.click((await confirmDialog()).getByRole('button', { name: 'Update' }));

    await waitFor(() => expect(mocks.toastError).toHaveBeenCalledExactlyOnceWith('EACCES: permission denied'));
    expect(mocks.toastSuccess).not.toHaveBeenCalled();
  });

  it('uses a generic message when the failure is not an Error', async () => {
    mocks.update.mockRejectedValue('boom');
    render(<CliUpdateControl />);

    fireEvent.click(controlButton());
    fireEvent.click((await confirmDialog()).getByRole('button', { name: 'Update' }));

    await waitFor(() => expect(mocks.toastError).toHaveBeenCalledExactlyOnceWith('Update failed'));
  });

  it('shows a disabled "Updating…" button while the update runs', () => {
    mocks.updating = true;

    render(<CliUpdateControl />);

    const button = screen.getByRole('button', { name: 'Updating…' });
    expect(button).toBeDisabled();
  });
});

describe('CliUpdateControl - versioned install (Stable / Latest menu)', () => {
  beforeEach(() => {
    mocks.info = makeInfo({ updateMode: UpdateMode.VERSIONED, packageManager: PackageManager.NPM, cliVersion: '2.0.0' });
  });

  async function openMenu() {
    fireEvent.click(controlButton());
    return within(await screen.findByRole('menu'));
  }

  it('does not show the menu until the button is clicked', () => {
    render(<CliUpdateControl />);

    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(controlButton()).toHaveAttribute('aria-expanded', 'false');
  });

  it('lists the Stable and Latest channels with their versions', async () => {
    render(<CliUpdateControl />);

    const menu = await openMenu();

    expect(menu.getByRole('menuitem', { name: /Stable.*2\.0\.5/ })).toBeInTheDocument();
    expect(menu.getByRole('menuitem', { name: /Latest.*2\.1\.0/ })).toBeInTheDocument();
  });

  it('updates to the stable version when Stable is picked and confirmed', async () => {
    mocks.update.mockResolvedValue('2.0.5');
    render(<CliUpdateControl />);

    fireEvent.click((await openMenu()).getByRole('menuitem', { name: /Stable/ }));
    fireEvent.click((await confirmDialog()).getByRole('button', { name: 'Update' }));

    await waitFor(() => expect(mocks.update).toHaveBeenCalledExactlyOnceWith('2.0.5'));
    await waitFor(() => expect(mocks.toastSuccess).toHaveBeenCalledExactlyOnceWith('Claude Code v2.0.5 Updated'));
  });

  it('updates to the latest version when Latest is picked and confirmed', async () => {
    render(<CliUpdateControl />);

    fireEvent.click((await openMenu()).getByRole('menuitem', { name: /Latest/ }));
    fireEvent.click((await confirmDialog()).getByRole('button', { name: 'Update' }));

    await waitFor(() => expect(mocks.update).toHaveBeenCalledExactlyOnceWith('2.1.0'));
  });

  it('closes the menu as soon as a channel is picked, and updates nothing if the confirmation is cancelled', async () => {
    render(<CliUpdateControl />);

    fireEvent.click((await openMenu()).getByRole('menuitem', { name: /Latest/ }));
    fireEvent.click((await confirmDialog()).getByRole('button', { name: 'Cancel' }));

    await waitFor(() => expect(screen.queryByRole('menu')).not.toBeInTheDocument());
    expect(mocks.update).not.toHaveBeenCalled();
  });

  it('cannot "update" to the version that is already installed', async () => {
    mocks.info = makeInfo({ updateMode: UpdateMode.VERSIONED, cliVersion: '2.0.5', stable: '2.0.5', latest: '2.1.0' });
    render(<CliUpdateControl />);

    const menu = await openMenu();

    expect(menu.getByRole('menuitem', { name: /Stable/ })).toBeDisabled();
    expect(menu.getByRole('menuitem', { name: /Latest/ })).toBeEnabled();
  });

  it('still lets the user move down to an older channel (a downgrade)', async () => {
    mocks.info = makeInfo({ updateMode: UpdateMode.VERSIONED, cliVersion: '2.2.0', stable: '2.0.5', latest: '2.1.0', updatable: true });
    render(<CliUpdateControl />);

    fireEvent.click((await openMenu()).getByRole('menuitem', { name: /Stable/ }));
    fireEvent.click((await confirmDialog()).getByRole('button', { name: 'Update' }));

    await waitFor(() => expect(mocks.update).toHaveBeenCalledExactlyOnceWith('2.0.5'));
  });

  it('leaves out a channel the registry could not resolve', async () => {
    mocks.info = makeInfo({ updateMode: UpdateMode.VERSIONED, stable: null });
    render(<CliUpdateControl />);

    const menu = await openMenu();

    expect(menu.queryByRole('menuitem', { name: /Stable/ })).not.toBeInTheDocument();
    expect(menu.getByRole('menuitem', { name: /Latest/ })).toBeInTheDocument();
  });

  it('disables the button and keeps the menu closed while updating', () => {
    mocks.updating = true;

    render(<CliUpdateControl />);

    expect(screen.getByRole('button', { name: 'Updating…' })).toBeDisabled();
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });
});
