import { describe, expect, it, vi } from 'vitest';
import { INSERT_INTO_COMPOSER_EVENT, appendToDraft, insertIntoComposer, quoteForReply } from '../composerEvents';

describe('composerEvents', () => {
  it('appends after a blank line, or stands alone in an empty draft', () => {
    expect(appendToDraft('', 'text')).toBe('text');
    expect(appendToDraft('  \n', 'text')).toBe('text');
    expect(appendToDraft('draft', 'text')).toBe('draft\n\ntext');
  });

  it('quotes every line and leaves a line to answer on', () => {
    expect(quoteForReply('first\n\nsecond\n')).toBe('> first\n>\n> second\n\n');
  });

  it('announces the text on the window', () => {
    const listener = vi.fn();
    window.addEventListener(INSERT_INTO_COMPOSER_EVENT, listener);
    insertIntoComposer('hello');
    window.removeEventListener(INSERT_INTO_COMPOSER_EVENT, listener);
    expect((listener.mock.calls[0][0] as CustomEvent).detail).toEqual({ text: 'hello' });
  });
});
