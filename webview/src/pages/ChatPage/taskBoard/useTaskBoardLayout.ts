import { useLayoutEffect, useState, type RefObject } from 'react';
import { CHAT_MIN_PX } from '../panels/BottomPanelHost';
import { useSideDockWidth } from '../panels/panelState';
import { readBoardWidth } from './boardState';

/** The narrowest the chat may become beside the board; below this the board goes over the chat. */
export const CHAT_MIN_BESIDE_BOARD_PX = 520;
/** The narrowest the side dock may become beside the board; below this the board goes over the dock. */
export const DOCK_MIN_BESIDE_BOARD_PX = 240;

/**
 * The board's width and whether it fits beside the chat and an open side dock. [root] is the chat
 * page's own box, so the session rail and the window both count.
 */
export function useTaskBoardLayout(root: RefObject<HTMLElement | null>, open: boolean) {
  const [width, setWidth] = useState(readBoardWidth);
  const [available, setAvailable] = useState(0);
  const beside = useSideDockWidth() > 0 ? CHAT_MIN_PX + DOCK_MIN_BESIDE_BOARD_PX : CHAT_MIN_BESIDE_BOARD_PX;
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
    // Not the content box: the board and the dock are padding of the page, which takes up a narrower
    // window's change alone while the chat stays at its least width.
    observer.observe(element, { box: 'border-box' });
    return () => observer.disconnect();
  }, [root, open]);
  return { width, setWidth, docked: available - width >= beside };
}
