import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { _resetRuntimeCache } from '@/config/environment';
import { availableCategories, availableEntries } from '../catalog';

type Markers = { __TAURI_INTERNALS__?: unknown };
const markers = () => window as unknown as Markers;

function clear(): void {
  delete markers().__TAURI_INTERNALS__;
  delete (globalThis as unknown as { Notification?: unknown }).Notification;
  _resetRuntimeCache();
}

function installBrowserNotifications(): void {
  (globalThis as unknown as { Notification: unknown }).Notification = class {
    static permission: NotificationPermission = 'default';
    static requestPermission = () => Promise.resolve('default' as NotificationPermission);
  };
}

const entryIds = () => availableEntries().map((entry) => entry.id);
const categoryIds = () => availableCategories().map((category) => category.id);

beforeEach(clear);
afterEach(clear);

describe('settings catalog in the desktop app', () => {
  beforeEach(() => {
    markers().__TAURI_INTERNALS__ = {};
    _resetRuntimeCache();
    // The webview has the browser Notification API; the desktop app must not offer to ask for it.
    installBrowserNotifications();
  });

  it('keeps the notification sound, on the behaviour page', () => {
    expect(categoryIds()).toContain('behaviour');
    expect(entryIds()).toContain('notification-sound');
  });

  it('does not ask for the browser notification permission', () => {
    expect(entryIds()).not.toContain('desktop-notifications');
  });

  it('shows the in-app review only: no IDE viewer choice and no overlay-or-tab choice', () => {
    const ids = entryIds();

    expect(ids).not.toContain('diff-surface');
    // The review is a sheet over the conversation; "overlay or new tab" is a browser setting.
    expect(ids).not.toContain('diff-presentation');
    expect(ids).toContain('diff-auto-open');
  });

  it('hides what only an IDE has: tool-window host mode, the selection chip and its focus key', () => {
    const ids = entryIds();

    expect(ids).not.toContain('host-mode');
    expect(ids).not.toContain('attach-editor-context');
    expect(ids).not.toContain('focus-input');
  });

  it('shows open-files-with, the terminal and developer tools', () => {
    const ids = entryIds();

    expect(ids).toContain('open-files-with');
    expect(ids).toContain('terminal-app');
    expect(ids).toContain('dev-tools');
  });
});
