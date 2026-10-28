import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

vi.mock('@/contexts/SettingsContext', () => ({
  useSettingsOrNull: () => null,
  useSettings: () => ({}),
}));

const openDevTools = vi.fn();
vi.mock('@/adapters', () => ({ getAdapter: () => ({ openDevTools }) }));

import { DevToolsRow } from '../DevToolsRow';

const button = () => screen.getByRole('button', { name: /Developer tools/i }) as HTMLButtonElement;

beforeEach(() => {
  openDevTools.mockReset().mockResolvedValue(undefined);
});

describe('DevToolsRow', () => {
  it('is always available: the app owns the webview it opens DevTools for', () => {
    render(<DevToolsRow />);

    expect(button().disabled).toBe(false);
  });

  it('asks the host to open the DevTools of the window', () => {
    render(<DevToolsRow />);

    fireEvent.click(button());

    expect(openDevTools).toHaveBeenCalledTimes(1);
  });
});
