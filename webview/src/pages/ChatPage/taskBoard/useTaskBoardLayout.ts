import { useLayoutEffect, useState, type RefObject } from 'react';
import { readBoardWidth } from './boardState';

/** The narrowest the chat may become beside the board; below this the board goes over the chat. */
export const CHAT_MIN_BESIDE_BOARD_PX = 520;

/**
 * The board's width and whether it fits beside the chat. [root] is the chat page's own box, so the
 * session rail and the window both count.
 */
export function useTaskBoardLayout(root: RefObject<HTMLElement | null>, open: boolean) {
  const [width, setWidth] = useState(readBoardWidth);
  const [available, setAvailable] = useState(0);
  useLayoutEffect(() => {
    const element = root.current;
    if (!open || !element) return;
    const measure = () => setAvailable(element.clientWidth);
    measure();
    if (typeof ResizeObserver === 'undefined') {
      window.addEventListener('resize', measure);
      return () => window.removeEventListener('resize', measure);
    }
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [root, open]);
  return { width, setWidth, docked: available - width >= CHAT_MIN_BESIDE_BOARD_PX };
}
