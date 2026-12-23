import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { StartWithSystemRow } from '../StartWithSystemRow';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));

const show = () => act(async () => { render(<StartWithSystemRow />); });

beforeEach(() => bridge.send.mockReset());

describe('StartWithSystemRow', () => {
  it('turns it on and shows what the system says then', async () => {
    bridge.send.mockImplementation(async (type: string) => ({ available: true, enabled: type === MessageType.SET_START_WITH_SYSTEM }));
    await show();
    const toggle = screen.getByRole('switch');
    expect(toggle.getAttribute('aria-checked')).toBe('false');
    await act(async () => { fireEvent.click(toggle); });
    expect(bridge.send).toHaveBeenCalledWith(MessageType.SET_START_WITH_SYSTEM, { enabled: true });
    expect(screen.getByRole('switch').getAttribute('aria-checked')).toBe('true');
  });

  it('is not there where the build cannot', async () => {
    bridge.send.mockResolvedValue({ available: false, enabled: false });
    await show();
    expect(screen.queryByRole('switch')).toBeNull();
  });
});
