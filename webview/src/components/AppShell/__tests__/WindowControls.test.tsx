import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { WindowControls } from '../WindowControls';

const adapter = {
  windowMinimize: vi.fn().mockResolvedValue(undefined),
  windowToggleMaximize: vi.fn().mockResolvedValue(undefined),
  windowClose: vi.fn().mockResolvedValue(undefined),
};
const chrome = vi.hoisted(() => ({ current: null as null | { decorated: boolean; maximized: boolean; platform: 'windows' } }));

vi.mock('@/adapters', () => ({ getAdapter: () => adapter }));
vi.mock('@/hooks/useWindowChrome', () => ({ useWindowChrome: () => chrome.current }));
vi.mock('@/i18n', () => ({
  useTranslation: () => ({
    t: (key: string) => ({
      'window.minimize': 'Minimize',
      'window.maximize': 'Maximize',
      'window.restore': 'Restore down',
      'window.close': 'Close',
    })[key] ?? key,
  }),
}));

afterEach(() => {
  cleanup();
  chrome.current = null;
  vi.clearAllMocks();
});

describe('WindowControls', () => {
  it('draws nothing while the OS draws the frame', () => {
    chrome.current = { decorated: true, maximized: false, platform: 'windows' };
    const view = render(<WindowControls />);
    expect(view.container).toBeEmptyDOMElement();
  });

  it('draws minimize, maximize and close at 46px, with names and tooltips', () => {
    chrome.current = { decorated: false, maximized: false, platform: 'windows' };
    const view = render(<WindowControls />);
    for (const name of ['Minimize', 'Maximize', 'Close']) {
      const button = screen.getByRole('button', { name });
      expect(button).toHaveAttribute('title', name);
      expect(button.className).toContain('w-[46px]');
    }
    // The three sit together, and the close button is the last one. The group carries no forced
    // direction, so a right-to-left window mirrors the row and close lands at the far left, as
    // Windows mirrors its own caption buttons.
    const buttons = screen.getAllByRole('button');
    expect(buttons.map(button => button.getAttribute('aria-label'))).toEqual(['Minimize', 'Maximize', 'Close']);
    expect(buttons[buttons.length - 1]).toHaveAccessibleName('Close');
    const group = view.container.querySelector('[data-window-controls]');
    expect(group).not.toHaveAttribute('dir');
    expect(screen.getByRole('button', { name: 'Close' }).className).toContain('hover:bg-state-error-fg');
  });

  it('asks the host for each action', () => {
    chrome.current = { decorated: false, maximized: false, platform: 'windows' };
    render(<WindowControls />);
    fireEvent.click(screen.getByRole('button', { name: 'Minimize' }));
    fireEvent.click(screen.getByRole('button', { name: 'Maximize' }));
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(adapter.windowMinimize).toHaveBeenCalledTimes(1);
    expect(adapter.windowToggleMaximize).toHaveBeenCalledTimes(1);
    expect(adapter.windowClose).toHaveBeenCalledTimes(1);
  });

  it('shows "restore" while the window is maximized', () => {
    chrome.current = { decorated: false, maximized: true, platform: 'windows' };
    render(<WindowControls />);
    expect(screen.getByRole('button', { name: 'Restore down' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Maximize' })).toBeNull();
  });
});
