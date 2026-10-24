interface Pool { observer: ResizeObserver; listeners: Set<() => void>; width: number }
const pools = new Map<HTMLElement, Pool>();
const styleListeners = new Set<() => void>();
let styles: MutationObserver | undefined;

/** Measured placeholders become invalid when wrapping, zoom or theme changes. */
export function observeMessageLayout(element: HTMLElement, invalidate: () => void) {
  const root = element.closest<HTMLElement>('[data-chat-scroll]');
  let pool = root ? pools.get(root) : undefined;
  if (root && !pool) {
    const next: Pool = { width: root.clientWidth, listeners: new Set(), observer: new ResizeObserver(entries => {
      const width = entries[0]?.contentRect?.width;
      if (width !== undefined && width !== next.width) {
        next.width = width;
        next.listeners.forEach(listener => listener());
      }
    }) };
    next.observer.observe(root);
    pool = next;
    pools.set(root, next);
  }
  pool?.listeners.add(invalidate);
  if (!styles) {
    styles = new MutationObserver(() => styleListeners.forEach(listener => listener()));
    styles.observe(document.documentElement, { attributes: true, attributeFilter: ['style', 'class', 'dir', 'data-density'] });
    styles.observe(document.body, { attributes: true, attributeFilter: ['style', 'class', 'data-density'] });
  }
  styleListeners.add(invalidate);
  return () => {
    pool?.listeners.delete(invalidate);
    if (root && pool?.listeners.size === 0) { pool.observer.disconnect(); pools.delete(root); }
    styleListeners.delete(invalidate);
    if (!styleListeners.size) { styles?.disconnect(); styles = undefined; }
  };
}
