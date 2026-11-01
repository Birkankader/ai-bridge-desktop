/**
 * The terminal panel's bridge to the app's own context menu.
 *
 * xterm keeps its selection on its own canvas, not in the DOM: `document.getSelection()`
 * is empty and its helper textarea holds nothing. Each terminal publishes its selection
 * under its own id, and the context menu's Copy reads the one belonging to the terminal
 * that was right-clicked. Paste is the same idea in the other direction: each mounted
 * terminal registers how to paste into itself (xterm's `paste`, which applies
 * bracketed-paste handling), and the menu calls the one belonging to that terminal.
 */
const selected = new Map<string, string>();

export function setTerminalSelection(terminalId: string, text: string): void {
  if (text) selected.set(terminalId, text);
  else selected.delete(terminalId);
}

export function terminalSelection(terminalId: string): string {
  return selected.get(terminalId) ?? '';
}

const pastes = new Map<string, (text: string) => void>();

/** Register (or, with null, remove) one terminal's paste function by its terminal id. */
export function registerTerminalPaste(
  terminalId: string,
  paste: ((text: string) => void) | null,
): void {
  if (paste) pastes.set(terminalId, paste);
  else pastes.delete(terminalId);
}

/** Paste into one terminal. False when that terminal has no view mounted. */
export function pasteIntoTerminal(terminalId: string, text: string): boolean {
  const paste = pastes.get(terminalId);
  if (!paste) return false;
  paste(text);
  return true;
}
