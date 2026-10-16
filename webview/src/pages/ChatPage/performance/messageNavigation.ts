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

/** Two finite frames let focus wake a suspended subtree before final positioning. */
export function revealMessageElement(element: HTMLElement): () => void {
  let disposed = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let frame = requestAnimationFrame(() => {
    if (disposed || !element.isConnected) return;
    element.focus({ preventScroll: true });
    frame = requestAnimationFrame(() => {
      if (disposed || !element.isConnected) return;
      element.scrollIntoView({ block: 'center', behavior: 'auto' });
      element.setAttribute('data-message-highlight', 'true');
      timer = setTimeout(() => element.removeAttribute('data-message-highlight'), 1800);
    });
  });
  return () => {
    disposed = true;
    cancelAnimationFrame(frame);
    if (timer !== undefined) clearTimeout(timer);
    element.removeAttribute('data-message-highlight');
  };
}
