import { describe, expect, it, vi } from 'vitest';
import { INSERT_INTO_COMPOSER_EVENT, SET_COMPOSER_DRAFT_EVENT, appendToDraft, insertIntoComposer, quoteForReply, setComposerDraft } from '../composerEvents';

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

  it('announces a draft to replace, on its own event', () => {
    const replace = vi.fn();
    const insert = vi.fn();
    window.addEventListener(SET_COMPOSER_DRAFT_EVENT, replace);
    window.addEventListener(INSERT_INTO_COMPOSER_EVENT, insert);
    setComposerDraft('/hello ');
    window.removeEventListener(SET_COMPOSER_DRAFT_EVENT, replace);
    window.removeEventListener(INSERT_INTO_COMPOSER_EVENT, insert);
    expect((replace.mock.calls[0][0] as CustomEvent).detail).toEqual({ text: '/hello ' });
    // Replacing is not appending: the insert channel stays untouched.
    expect(insert).not.toHaveBeenCalled();
  });
});
