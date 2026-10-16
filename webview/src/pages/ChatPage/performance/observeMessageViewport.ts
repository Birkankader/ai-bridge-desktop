type EntryListener = (visible: boolean) => void;
interface Pool { observer: IntersectionObserver; listeners: Map<Element, EntryListener> }
const pools = new Map<Element | null, Pool>();

/** One observer per scroll container, with a screen of overscan for fast scrolling. */
export function observeMessageViewport(element: HTMLElement, listener: EntryListener): () => void {
  if (typeof IntersectionObserver === 'undefined') return () => {};
  const root = element.closest('[data-chat-scroll]');
  let pool = pools.get(root);
  if (!pool) {
    const listeners = new Map<Element, EntryListener>();
    const observer = new IntersectionObserver(entries => {
      entries.forEach(entry => listeners.get(entry.target)?.(entry.isIntersecting));
    }, { root, rootMargin: '800px 0px', threshold: 0 });
    pool = { observer, listeners };
    pools.set(root, pool);
  }
  pool.listeners.set(element, listener);
  pool.observer.observe(element);
  return () => {
    pool.listeners.delete(element);
    pool.observer.unobserve(element);
    if (pool.listeners.size === 0) {
      pool.observer.disconnect();
      pools.delete(root);
    }
  };
}
