import { describe, it, expect, vi } from 'vitest';

const clear = vi.hoisted(() => ({ clearConversation: vi.fn(() => Promise.resolve()) }));
vi.mock('../../../clearConversation', () => clear);

import { getContextItems } from '../items';
import { TOGGLE_RAIL_EVENT } from '@/components/AppShell/railState';
import { StaticItem } from '../../../types';
import type { CommandPaletteServices } from '../../../types';

const contextItems = getContextItems();

const byId = (id: string): StaticItem =>
  contextItems.find((item) => item.id === id) as StaticItem;

describe('contextItems — open-workflows', () => {
  it('is a search-only item that surfaces under the /workflows query', () => {
    const wf = byId('open-workflows');
    expect(wf).toBeDefined();
    expect(wf.label).toBe('Background tasks');
    expect(wf.searchOnly).toBe(true);
    expect(wf.keywords).toContain('workflows');
  });

  it('opens the Background tasks panel without sending a message to Claude', async () => {
    const openPanel = vi.fn();
    const sendMessage = vi.fn();
    const services = {
      chatStream: { sendMessage },
      workflowState: { openPanel },
    } as unknown as CommandPaletteServices;

    const wf = byId('open-workflows');
    wf._bind(() => services);

    await wf.execute();

    expect(openPanel).toHaveBeenCalledTimes(1);
    expect(sendMessage).not.toHaveBeenCalled();
  });
});

describe('contextItems — toggle-sidebar', () => {
  it('is found by typing only, because its button is always in sight, and shows its shortcut', () => {
    const item = byId('toggle-sidebar');
    expect(item).toBeDefined();
    expect(item.label).toBe('Toggle sidebar');
    expect(item.searchOnly).toBe(true);
    expect(item.keywords).toContain('sidebar');
    expect(item.valueComponent).toBeDefined();
  });

  it('asks the app shell to show or hide the rail, and sends nothing to Claude', async () => {
    const heard = vi.fn();
    const sendMessage = vi.fn();
    window.addEventListener(TOGGLE_RAIL_EVENT, heard);
    try {
      const item = byId('toggle-sidebar');
      item._bind(() => ({ chatStream: { sendMessage } }) as unknown as CommandPaletteServices);
      await item.execute();
    } finally {
      window.removeEventListener(TOGGLE_RAIL_EVENT, heard);
    }
    expect(heard).toHaveBeenCalledTimes(1);
    expect(sendMessage).not.toHaveBeenCalled();
  });
});

describe('contextItems — clear-conversation', () => {
  it('says that it stops the chat, and answers to the name of the command', () => {
    const item = byId('clear-conversation');
    expect(item.label).toBe('Stop and start a new chat (/clear)');
    expect(item.keywords).toContain('clear');
  });

  it('runs the same clear as /clear, which asks before stopping a chat that is working', async () => {
    const services = { chatStream: {}, session: {} } as unknown as CommandPaletteServices;
    const item = byId('clear-conversation');
    item._bind(() => services);
    await item.execute();
    expect(clear.clearConversation).toHaveBeenCalledTimes(1);
    expect(clear.clearConversation).toHaveBeenCalledWith(services);
  });
});
