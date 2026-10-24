import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { useState } from 'react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createDeferredView } from '../DeferredView';
import { SettingsOverlay } from '@/pages/SettingsPage/SettingsOverlay';

vi.mock('@/api/errorReporting', () => ({ reportClientError: vi.fn() }));

function pendingView() {
  let resolve!: (module: { default: (props: { asOverlay?: boolean }) => JSX.Element }) => void;
  const promise = new Promise<{ default: (props: { asOverlay?: boolean }) => JSX.Element }>(yes => { resolve = yes; });
  return { promise, resolve };
}

describe('deferred optional views', () => {
  beforeEach(() => { vi.spyOn(console, 'error').mockImplementation(() => {}); });
  afterEach(() => { vi.restoreAllMocks(); });

  it('waits until the view is opened and keeps the chat draft mounted while it loads', async () => {
    const pending = pendingView();
    const load = vi.fn(() => pending.promise);
    const Settings = createDeferredView(load);
    function Frame() {
      const [open, setOpen] = useState(false);
      return <>
        <input aria-label="Chat draft" defaultValue="Unsent message" />
        <button onClick={() => setOpen(true)}>Open settings</button>
        {open && <Settings asOverlay />}
      </>;
    }
    render(<Frame />);
    const draft = screen.getByRole('textbox', { name: 'Chat draft' });
    expect(load).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Open settings' }));
    expect(screen.getByRole('status')).toHaveTextContent('Loading');
    expect(load).toHaveBeenCalledTimes(1);
    fireEvent.change(draft, { target: { value: 'Still editing while settings loads' } });

    await act(async () => {
      pending.resolve({ default: props => <div>{props.asOverlay ? 'Settings overlay' : 'Settings page'}</div> });
    });
    expect(screen.getByText('Settings overlay')).toBeInTheDocument();
    expect(screen.getByRole('textbox', { name: 'Chat draft' })).toBe(draft);
    expect(draft).toHaveValue('Still editing while settings loads');
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
  });

  it('retries a failed import locally without losing the sibling chat', async () => {
    const load = vi.fn()
      .mockRejectedValueOnce(new Error('Failed to fetch dynamically imported module'))
      .mockResolvedValueOnce({ default: () => <div>Settings ready</div> });
    const Settings = createDeferredView(load);
    render(<><input aria-label="Chat draft" defaultValue="Keep this draft" /><Settings /></>);
    const draft = screen.getByRole('textbox', { name: 'Chat draft' });
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('Something went wrong'));
    expect(draft).toHaveValue('Keep this draft');

    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    await waitFor(() => expect(screen.getByText('Settings ready')).toBeInTheDocument());
    expect(load).toHaveBeenCalledTimes(2);
    expect(screen.getByRole('textbox', { name: 'Chat draft' })).toBe(draft);
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('can close a settings overlay with Escape before its chunk is available', async () => {
    const pending = pendingView();
    const Settings = createDeferredView(() => pending.promise);
    function Frame() {
      const location = useLocation();
      return <>
        <input aria-label="Chat draft" defaultValue="Preserved after closing" />
        <span>{location.pathname}</span>
        {location.state?.backgroundLocation && <SettingsOverlay><Settings asOverlay /></SettingsOverlay>}
      </>;
    }
    render(
      <MemoryRouter initialEntries={[{
        pathname: '/settings/general',
        state: { backgroundLocation: { pathname: '/sessions/conversation', search: '?workingDir=project' } },
      }]}>
        <Frame />
      </MemoryRouter>,
    );
    const draft = screen.getByRole('textbox', { name: 'Chat draft' });
    expect(screen.getByRole('status')).toHaveTextContent('Loading');
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => expect(screen.getByText('/sessions/conversation')).toBeInTheDocument());
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
    expect(screen.getByRole('textbox', { name: 'Chat draft' })).toBe(draft);
    expect(draft).toHaveValue('Preserved after closing');
    await act(async () => { pending.resolve({ default: () => <div>Closed settings</div> }); });
    expect(screen.queryByText('Closed settings')).not.toBeInTheDocument();
  });
});
