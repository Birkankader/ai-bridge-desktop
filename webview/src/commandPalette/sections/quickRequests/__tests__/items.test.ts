import { describe, expect, it, vi } from 'vitest';
import { getQuickRequestItems } from '../items';
import { INSERT_INTO_COMPOSER_EVENT } from '@/pages/ChatPage/ChatInput/composerEvents';

describe('quick requests', () => {
  it('writes the request into the composer for editing instead of sending it', async () => {
    const explain = getQuickRequestItems().find(item => item.id === 'quick-explain')!;
    expect(explain.label).toBe('Explain the code');
    expect(explain.keywords).toContain('/explain');

    const inserted = vi.fn();
    window.addEventListener(INSERT_INTO_COMPOSER_EVENT, inserted);
    await explain.execute();
    window.removeEventListener(INSERT_INTO_COMPOSER_EVENT, inserted);

    expect((inserted.mock.calls[0][0] as CustomEvent).detail).toEqual({
      text: 'Explain how the code in the file I mention works and the important decisions behind it.',
    });
  });
});
