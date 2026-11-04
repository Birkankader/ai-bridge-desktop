/** Elements that act on a press themselves, so the press is theirs, not the composer's. */
const CONTROLS = 'button, a, input, textarea, select, [role="button"], [role="menuitem"], [contenteditable]';

/**
 * The elements the event travelled through, innermost first.
 *
 * Read from the composed path, not `e.target`. The review diff draws its
 * editable side inside a shadow root, and the platform retargets `e.target` to
 * the host element — `<diffs-container>`, which matches none of the selectors
 * above. A click meant to put the caret in a proposed edit then read as a click
 * on empty space, and the proposed side could never be typed into. `closest()`
 * cannot see past a shadow boundary; the path holds the real element. Same
 * reason as isTypingTarget in useApprovalKeyboard.
 */
function pathOf(event: Event): HTMLElement[] {
  const path = typeof event.composedPath === 'function' ? event.composedPath() : [event.target];
  return path.filter((node): node is HTMLElement => node instanceof HTMLElement);
}

/** Whether the press landed on a control that handles it. */
export function pressedControl(event: Event): boolean {
  return pathOf(event).some(node => node.matches(CONTROLS));
}

/**
 * Whether the press landed in a bottom panel (the terminal or the file panel) or
 * the task board. They own their own focus: the composer must not take it when
 * the user clicks a terminal to type into it, a tree row to move through it, or a
 * task card to read it.
 */
export function pressedBottomPanel(event: Event): boolean {
  return pathOf(event).some(node => node.hasAttribute('data-bottom-panel') || node.hasAttribute('data-task-board'));
}

/**
 * Whether the press landed in the transcript.
 *
 * A press there can be the start of a text selection, so it must keep its
 * default: preventing it is what made past messages impossible to select, and
 * a right-click handled the same way threw an existing selection away before
 * it could be copied.
 */
export function pressedTranscript(event: Event): boolean {
  return pathOf(event).some(node => node.hasAttribute('data-chat-scroll'));
}

/**
 * Whether the press landed in the card of a question waiting on the user (the
 * approval prompt drawn at the end of the stream). Its blank areas are part of
 * the card, not of the transcript, so a click there keeps focus where it is.
 */
export function pressedPromptDock(event: Event): boolean {
  return pathOf(event).some(node => node.hasAttribute('data-prompt-dock'));
}

/**
 * Whether a click in the transcript is a plain click that may hand focus to the
 * composer.
 *
 * A click that ends a drag, or the second click of a double-click, leaves text
 * selected; moving focus then would take the selection away again.
 */
export function isPlainTranscriptClick(event: MouseEvent, selection: Selection | null): boolean {
  if (event.button !== 0 || event.detail > 1) return false;
  if (selection && !selection.isCollapsed) return false;
  return !pressedControl(event) && !pressedPromptDock(event);
}
