import { describe, it, expect, vi, beforeEach } from 'vitest';
import type { CommandPaletteServices } from '../../../types';

const clear = vi.hoisted(() => ({ clearConversation: vi.fn(() => Promise.resolve()) }));
vi.mock('../../../clearConversation', () => clear);

import { ClearCommand } from '../ClearCommand';

describe('ClearCommand', () => {
  beforeEach(() => clear.clearConversation.mockClear());

  it('leaves the chat through the one clear that asks first, with the services it was given', async () => {
    const services = { chatStream: {}, session: {} } as unknown as CommandPaletteServices;
    const command = new ClearCommand();
    command._bind(() => services);
    await command.execute();
    expect(clear.clearConversation).toHaveBeenCalledTimes(1);
    expect(clear.clearConversation).toHaveBeenCalledWith(services);
  });
});
