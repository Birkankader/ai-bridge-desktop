import { describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/react';

// A page that names the window. The host copies document.title to the native window title (WebView2 does not),
// so a page that leaves a chat's title behind leaves the window named after that chat.
vi.mock('@/contexts', () => ({
  useWorkingDir: () => ({ setWorkingDirectory: vi.fn() }),
}));
vi.mock('../../../contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send: vi.fn(() => new Promise(() => {})), isConnected: true, subscribe: () => () => {} }),
}));

import { ProjectSelectorPage } from '../index';

describe('ProjectSelectorPage window title', () => {
  it('names the window after the app, replacing the title a chat left behind', () => {
    document.title = 'Fix the build';
    render(<ProjectSelectorPage />);
    expect(document.title).toBe('AI Bridge');
  });
});
