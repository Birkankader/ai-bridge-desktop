/**
 * The message colors reach CSS as channel variables on <html>; workbench.css
 * falls back to the theme accent when they are absent. A malformed value must
 * fall back too rather than paint the bubbles with a broken rgb().
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { SettingsProvider } from '../SettingsContext';
import { SettingKey } from '@/types/settings';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { messageColorChannels, isMessageColor } from '@/utils/messageColors';

const mockSend = vi.fn(() => new Promise(() => { /* never resolves */ }));
const mockSubscribe = vi.fn(() => () => { /* unsubscribe noop */ });

vi.mock('../BridgeContext', () => ({
  useBridgeContext: () => ({ isConnected: false, send: mockSend, subscribe: mockSubscribe }),
}));

vi.mock('../WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory: '/test/workspace', setWorkingDirectory: vi.fn() }),
}));

function renderWith(settings: Record<string, unknown>) {
  localStorage.setItem('ai-bridge-settings', JSON.stringify(settings));
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <SettingsProvider><div /></SettingsProvider>
    </QueryClientProvider>,
  );
}

const style = () => document.documentElement.style;

beforeEach(() => {
  localStorage.clear();
  style().removeProperty('--user-message-rgb');
  style().removeProperty('--message-nav-rgb');
});

describe('message colors', () => {
  it('converts #RRGGBB to rgb channels', () => {
    expect(messageColorChannels('#3574F0')).toBe('53 116 240');
    expect(messageColorChannels('#000000')).toBe('0 0 0');
    expect(isMessageColor('#abcdef')).toBe(true);
    expect(isMessageColor('#abc')).toBe(false);
    expect(isMessageColor(null)).toBe(false);
  });

  it('sets both variables from the settings', async () => {
    renderWith({ [SettingKey.USER_MESSAGE_COLOR]: '#D9468F', [SettingKey.MESSAGE_NAVIGATOR_COLOR]: '#14B8A6' });
    await waitFor(() => {
      expect(style().getPropertyValue('--user-message-rgb')).toBe('217 70 143');
      expect(style().getPropertyValue('--message-nav-rgb')).toBe('20 184 166');
    });
  });

  it('leaves the variables unset for null or malformed values', async () => {
    style().setProperty('--user-message-rgb', '1 2 3');
    renderWith({ [SettingKey.USER_MESSAGE_COLOR]: 'red', [SettingKey.MESSAGE_NAVIGATOR_COLOR]: null });
    await waitFor(() => {
      expect(style().getPropertyValue('--user-message-rgb')).toBe('');
      expect(style().getPropertyValue('--message-nav-rgb')).toBe('');
    });
  });
});
