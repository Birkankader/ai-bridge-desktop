import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MessageType } from '@/shared';

/** The card above the user's name: the update on offer, and after it the way to its release notes. */

type Handler = (message: { payload?: unknown }) => void;
const handlers = new Map<string, Set<Handler>>();
const send = vi.fn();
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({
    isConnected: true,
    send,
    subscribe: (type: string, handler: Handler) => {
      if (!handlers.has(type)) handlers.set(type, new Set());
      handlers.get(type)!.add(handler);
      return () => handlers.get(type)!.delete(handler);
    },
  }),
}));

import { AppUpdateProvider } from '@/contexts/AppUpdateContext';
import { WhatsNewHost } from '@/components/WhatsNew/WhatsNewHost';
import { resetWhatsNewForTests, WHATS_NEW_KEY } from '@/components/WhatsNew/whatsNewStore';
import { RailUpdateCard } from '../RailUpdateCard';

const UPDATE = { version: '0.15.0', currentVersion: '0.14.0', notes: '- Next.' };
const push = (type: MessageType, payload: unknown) =>
  act(() => { handlers.get(type)?.forEach((handler) => handler({ payload })); });
const card = () => screen.queryByTestId('rail-update-card');
const button = (name: string) => screen.getByRole('button', { name });
const stored = () => JSON.parse(localStorage.getItem(WHATS_NEW_KEY) ?? 'null');

const onNavigate = vi.fn();
async function mount() {
  render(<AppUpdateProvider><RailUpdateCard onNavigate={onNavigate} /><WhatsNewHost /></AppUpdateProvider>);
  await act(async () => {});
}

/** The first start of 0.14.0, whose notes the update left. */
function updated() {
  localStorage.setItem(WHATS_NEW_KEY, JSON.stringify({ version: '0.14.0', notes: '- Faster start.', seen: false }));
}

beforeEach(() => {
  handlers.clear();
  onNavigate.mockClear();
  send.mockReset();
  send.mockResolvedValue({ status: 'ok', available: false, currentVersion: '0.14.0' });
  sessionStorage.clear();
  localStorage.clear();
  resetWhatsNewForTests();
});
afterEach(cleanup);

describe('RailUpdateCard', () => {
  it('draws nothing without an update, without notes, and without the provider', async () => {
    await mount();
    expect(card()).toBeNull();
    cleanup();
    render(<RailUpdateCard onNavigate={onNavigate} />);
    expect(card()).toBeNull();
  });

  it('offers a newer version and installs it on the click', async () => {
    await mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    expect(card()).toHaveTextContent('AI Bridge 0.15.0 is available');
    expect(card()).toHaveTextContent('Installs by itself when AI Bridge is idle.');
    await act(async () => { fireEvent.click(button('Install and restart')); });
    expect(send).toHaveBeenCalledWith(MessageType.INSTALL_UPDATE);
  });

  it('says how far an install is with no button to press, and why one waits', async () => {
    await mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    push(MessageType.UPDATE_PROGRESS, { phase: 'downloading', downloaded: 40, total: 100 });
    expect(screen.getByRole('progressbar')).toHaveAttribute('value', '40');
    expect(screen.queryByRole('button')).toBeNull();

    push(MessageType.UPDATE_PROGRESS, { phase: 'busy', reason: 'backgroundTasks', count: 2 });
    expect(card()).toHaveTextContent('2 background tasks will be stopped.');
    await act(async () => { fireEvent.click(button('Install anyway')); });
    expect(send).toHaveBeenCalledWith(MessageType.INSTALL_UPDATE, { allowBackgroundTasks: true });
  });

  it('goes away with "not now" and comes back for a newer version', async () => {
    await mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    fireEvent.click(button('Dismiss'));
    expect(card()).toBeNull();
    push(MessageType.UPDATE_AVAILABLE, { ...UPDATE, version: '0.16.0' });
    expect(card()).toHaveTextContent('AI Bridge 0.16.0 is available');
  });

  it('after an update leads to its release notes, once', async () => {
    updated();
    await mount();
    expect(card()).toHaveTextContent('Updated to 0.14.0');
    expect(screen.queryByRole('dialog')).toBeNull();
    fireEvent.click(button("See what's new"));
    expect(await screen.findByRole('dialog')).toHaveTextContent('Faster start.');
    expect(onNavigate).toHaveBeenCalledTimes(1);
    expect(card()).toBeNull();
    expect(stored().seen).toBe(true);
  });

  it('can be closed without reading, and stays closed', async () => {
    updated();
    await mount();
    fireEvent.click(button('Dismiss'));
    expect(card()).toBeNull();
    expect(screen.queryByRole('dialog')).toBeNull();
    cleanup();
    resetWhatsNewForTests();
    await mount();
    expect(card()).toBeNull();
  });

  it('gives an offered update the place first, and keeps the unread notes for after it', async () => {
    updated();
    await mount();
    push(MessageType.UPDATE_AVAILABLE, UPDATE);
    expect(screen.getAllByTestId('rail-update-card')).toHaveLength(1);
    expect(card()).toHaveTextContent('AI Bridge 0.15.0 is available');
    fireEvent.click(button('Dismiss'));
    expect(card()).toHaveTextContent('Updated to 0.14.0');
  });
});
