import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { useState } from 'react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createDeferredView } from '../DeferredView';
import { useSettingsNavigation } from '@/hooks/useSettingsNavigation';
import { CLOSE_SETTINGS_EVENT } from '@/utils/openSettingsAt';

vi.mock('@/api/errorReporting', () => ({ reportClientError: vi.fn() }));

function pendingView() {
  let resolve!: (module: { default: (props: { withDraft?: boolean }) => JSX.Element }) => void;
  const promise = new Promise<{ default: (props: { withDraft?: boolean }) => JSX.Element }>(yes => { resolve = yes; });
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
        {open && <Settings withDraft />}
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
      pending.resolve({ default: props => <div>{props.withDraft ? 'Settings beside a draft' : 'Settings page'}</div> });
    });
    expect(screen.getByText('Settings beside a draft')).toBeInTheDocument();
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
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('This page could not be shown.'));
    expect(draft).toHaveValue('Keep this draft');

    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    await waitFor(() => expect(screen.getByText('Settings ready')).toBeInTheDocument());
    expect(load).toHaveBeenCalledTimes(2);
    expect(screen.getByRole('textbox', { name: 'Chat draft' })).toBe(draft);
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('can leave settings with Back to chat before their chunk is available, while Escape stays', async () => {
    const pending = pendingView();
    const Settings = createDeferredView(() => pending.promise);
    function Frame() {
      const location = useLocation();
      useSettingsNavigation();
      return <>
        <input aria-label="Chat draft" defaultValue="Preserved after closing" />
        <span>{location.pathname}</span>
        {location.pathname.startsWith('/settings') && <Settings withDraft />}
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
    // Escape no longer leaves settings; only the rail's Back to chat does.
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.getByText('/settings/general')).toBeInTheDocument();
    act(() => { window.dispatchEvent(new CustomEvent(CLOSE_SETTINGS_EVENT)); });
    await waitFor(() => expect(screen.getByText('/sessions/conversation')).toBeInTheDocument());
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
    expect(screen.getByRole('textbox', { name: 'Chat draft' })).toBe(draft);
    expect(draft).toHaveValue('Preserved after closing');
    await act(async () => { pending.resolve({ default: () => <div>Closed settings</div> }); });
    expect(screen.queryByText('Closed settings')).not.toBeInTheDocument();
  });
});
