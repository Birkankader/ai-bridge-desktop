import { useEffect } from 'react';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { isDesktop } from '@/config/environment';

/**
 * The "drop here" highlight on the composer while files are dragged over the
 * window in the desktop app.
 *
 * The desktop host handles file drops itself (`dragDropEnabled`), so the page
 * receives no HTML5 `dragover` for them and the window-level listeners that draw
 * the highlight in a browser never fire. The host reports the same gesture as
 * enter / over / leave / drop events instead; those show and hide the same
 * highlight. The drop itself is not handled here: the host sends the paths as
 * `NATIVE_DROP_ENTRIES`, which the composer already turns into attachments.
 *
 * Does nothing outside the desktop app. On Windows the host takes no drop of its own and sends
 * none of these events: WebView2 gives the page the HTML5 drag events, which draw the same
 * highlight (see `pageDrop.ts`).
 */
export function useDesktopDropHighlight(setDragOver: (over: boolean) => void): void {
  useEffect(() => {
    if (!isDesktop()) return;
    let disposed = false;
    let unlisten: (() => void) | null = null;

    getCurrentWebviewWindow()
      .onDragDropEvent((event) => {
        switch (event.payload.type) {
          case 'enter':
          case 'over':
            setDragOver(true);
            break;
          case 'leave':
          case 'drop':
            setDragOver(false);
            break;
        }
      })
      .then((stop) => {
        // Unmounted before the host answered: stop at once rather than leak the listener.
        if (disposed) stop();
        else unlisten = stop;
      })
      .catch((error) => console.warn('[ChatInput] Could not listen for file drags', error));

    return () => {
      disposed = true;
      unlisten?.();
      setDragOver(false);
    };
  }, [setDragOver]);
}
