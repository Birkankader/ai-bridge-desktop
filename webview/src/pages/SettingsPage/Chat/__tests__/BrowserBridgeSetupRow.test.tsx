import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MessageType } from '@/shared';
import { BrowserBridgeSetupRow } from '../BrowserBridgeSetupRow';

const bridge = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));
const page = vi.hoisted(() => ({ remote: false }));
vi.mock('@/config/environment', async importOriginal => ({
  ...(await importOriginal<typeof import('@/config/environment')>()),
  isRemotePage: () => page.remote,
}));

const folder = 'C:\\Apps\\AI Bridge\\browser-bridge';
const clipboard = vi.fn();
beforeEach(() => {
  page.remote = false;
  bridge.send.mockReset();
  clipboard.mockReset();
  vi.stubGlobal('navigator', Object.assign(Object.create(window.navigator), { clipboard: {writeText: clipboard} }));
});
afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

it('prepares only a detected browser, after copying the installed path', async () => {
  bridge.send.mockResolvedValueOnce({folder, browsers: ['edge']}).mockResolvedValueOnce({});
  render(<BrowserBridgeSetupRow />);
  const button = await screen.findByRole('button', {name: 'Set up in Edge'});
  expect(screen.queryByRole('button', {name: 'Set up in Chrome'})).toBeNull();
  await act(async () => { fireEvent.click(button); });
  expect(clipboard).toHaveBeenCalledWith(folder);
  expect(bridge.send).toHaveBeenLastCalledWith(MessageType.OPEN_BROWSER_BRIDGE_SETUP, {browser: 'edge'});
  expect(screen.getByRole('status')).toHaveTextContent('Folder path copied');
});

it('offers the path when copying fails and reports a browser launch error', async () => {
  clipboard.mockRejectedValue(new Error('denied'));
  bridge.send.mockResolvedValueOnce({folder, browsers: ['chrome']}).mockRejectedValueOnce(new Error('Browser unavailable'));
  render(<BrowserBridgeSetupRow />);
  const button = await screen.findByRole('button', {name: 'Set up in Chrome'});
  await act(async () => { fireEvent.click(button); });
  expect(screen.getByRole('status')).toHaveTextContent(folder);
  expect(screen.getByRole('alert')).toHaveTextContent('Browser unavailable');
});

it('keeps setup on the desktop', () => {
  page.remote = true;
  render(<BrowserBridgeSetupRow />);
  expect(bridge.send).not.toHaveBeenCalled();
});
