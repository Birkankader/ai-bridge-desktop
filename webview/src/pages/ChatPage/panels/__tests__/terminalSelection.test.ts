import { describe, expect, it } from 'vitest';
import {
  pasteIntoTerminal,
  registerTerminalPaste,
  setTerminalSelection,
  terminalSelection,
} from '../terminalSelection';

describe('the terminal context-menu store', () => {
  it('keeps each terminal\'s selection and paste path apart', () => {
    const pasted: Array<[string, string]> = [];
    registerTerminalPaste('a', (text) => pasted.push(['a', text]));
    registerTerminalPaste('b', (text) => pasted.push(['b', text]));
    setTerminalSelection('a', 'one');
    setTerminalSelection('b', 'two');
    expect(terminalSelection('a')).toBe('one');
    expect(terminalSelection('b')).toBe('two');
    // The menu pastes into the terminal it was opened on, not into the last one.
    expect(pasteIntoTerminal('b', 'text')).toBe(true);
    expect(pasted).toEqual([['b', 'text']]);
    registerTerminalPaste('b', null);
    expect(pasteIntoTerminal('b', 'later')).toBe(false);
    setTerminalSelection('a', '');
    expect(terminalSelection('a')).toBe('');
    expect(terminalSelection('b')).toBe('two');
  });
});
