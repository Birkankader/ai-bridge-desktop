export const CHAT_NAVIGATE_TO_MESSAGE_EVENT = 'conversation-message-target';
export interface MessageNavigationTarget { sessionId: string; messageUuid: string }

let pendingTarget: MessageNavigationTarget | null = null;
export function getPendingMessageTarget() { return pendingTarget; }
export function clearPendingMessageTarget(target: MessageNavigationTarget) {
  if (pendingTarget?.sessionId === target.sessionId && pendingTarget.messageUuid === target.messageUuid) pendingTarget = null;
}
/** Also retains a target sent before a newly opened chat page has mounted. */
export function requestMessageNavigation(target: MessageNavigationTarget) {
  pendingTarget = target;
  window.dispatchEvent(new CustomEvent(CHAT_NAVIGATE_TO_MESSAGE_EVENT, { detail: target }));
}

/**
 * How long the target is held in place after the jump. The messages around it
 * were suspended and wake up as they come into view; one that renders taller
 * or shorter than it was drawn moves the target off the spot it was put on.
 */
const SETTLE_MS = 700;
/** Any of these means the user is scrolling on their own, and the hold stops. */
const USER_SCROLL_EVENTS = ['wheel', 'touchstart', 'keydown', 'mousedown'] as const;

/** Two finite frames let focus wake a suspended subtree before final positioning. */
export function revealMessageElement(element: HTMLElement): () => void {
  let disposed = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let frame = 0;
  let settleUntil = 0;
  let settledTop = 0;
  const stopSettling = () => {
    settleUntil = 0;
    USER_SCROLL_EVENTS.forEach(type => window.removeEventListener(type, stopSettling, true));
  };
  const settle = () => {
    if (disposed || !element.isConnected || Date.now() > settleUntil) return stopSettling();
    if (Math.abs(element.getBoundingClientRect().top - settledTop) > 2) {
      element.scrollIntoView({ block: 'center', behavior: 'auto' });
      settledTop = element.getBoundingClientRect().top;
    }
    frame = requestAnimationFrame(settle);
  };
  frame = requestAnimationFrame(() => {
    if (disposed || !element.isConnected) return;
    element.focus({ preventScroll: true });
    frame = requestAnimationFrame(() => {
      if (disposed || !element.isConnected) return;
      element.scrollIntoView({ block: 'center', behavior: 'auto' });
      element.setAttribute('data-message-highlight', 'true');
      timer = setTimeout(() => element.removeAttribute('data-message-highlight'), 1800);
      settledTop = element.getBoundingClientRect().top;
      settleUntil = Date.now() + SETTLE_MS;
      USER_SCROLL_EVENTS.forEach(type => window.addEventListener(type, stopSettling, { capture: true, passive: true }));
      frame = requestAnimationFrame(settle);
    });
  });
  return () => {
    disposed = true;
    cancelAnimationFrame(frame);
    stopSettling();
    if (timer !== undefined) clearTimeout(timer);
    element.removeAttribute('data-message-highlight');
  };
}
