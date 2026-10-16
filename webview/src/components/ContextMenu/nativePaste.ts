/**
 * Ask the IDE to paste into the focused field, as ⌘V/Ctrl+V would.
 *
 * Inside the IDE the page cannot read the clipboard itself: JCEF answers no
 * permission prompt but the microphone's, so `navigator.clipboard.readText()`
 * is refused. The browser's own paste needs no permission, and the IDE can
 * trigger it. The request rides the page→IDE channel the OSR repaint nudge
 * already shares (`__notifyStreamingState`, injected by ClaudeCodePanel).
 *
 * @returns false outside the IDE, where the caller reads the clipboard itself.
 */
export function requestNativePaste(): boolean {
  const notify = (window as unknown as { __notifyStreamingState?: (state: string) => void }).__notifyStreamingState;
  if (typeof notify !== 'function') return false;
  notify('paste');
  return true;
}
