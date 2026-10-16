import { isPageActive, PANEL_VISIBILITY_EVENT } from './performance/usePageActivity';

/**
 * Measure only when scrolling or layout changes. Watching the viewport alone
 * misses transcript growth, so also watch its direct children (message area and
 * bottom marker), without observing every streamed text mutation in their subtrees.
 */
export function observeChatScroll(element: HTMLElement, measure: () => void) {
  let frame: number | null = null;
  let disposed = false;
  const schedule = () => {
    if (disposed || !isPageActive() || frame !== null) return;
    frame = requestAnimationFrame(() => {
      frame = null;
      if (!disposed && isPageActive()) measure();
    });
  };

  const resize = new ResizeObserver(schedule);
  resize.observe(element);
  const children = new Set<Element>();
  const observeChildren = () => {
    const current = new Set(element.children);
    for (const child of children) {
      if (!current.has(child)) {
        resize.unobserve(child);
        children.delete(child);
      }
    }
    for (const child of current) {
      if (!children.has(child)) {
        children.add(child);
        resize.observe(child);
      }
    }
    schedule();
  };
  const mutations = new MutationObserver(observeChildren);
  mutations.observe(element, { childList: true });
  observeChildren();

  const onVisibilityChange = () => {
    if (!isPageActive() && frame !== null) {
      cancelAnimationFrame(frame);
      frame = null;
    } else {
      schedule();
    }
  };
  element.addEventListener('scroll', schedule, { passive: true });
  document.addEventListener('visibilitychange', onVisibilityChange);
  window.addEventListener(PANEL_VISIBILITY_EVENT, onVisibilityChange);

  return {
    schedule,
    dispose() {
      disposed = true;
      if (frame !== null) cancelAnimationFrame(frame);
      resize.disconnect();
      mutations.disconnect();
      element.removeEventListener('scroll', schedule);
      document.removeEventListener('visibilitychange', onVisibilityChange);
      window.removeEventListener(PANEL_VISIBILITY_EVENT, onVisibilityChange);
    },
  };
}
