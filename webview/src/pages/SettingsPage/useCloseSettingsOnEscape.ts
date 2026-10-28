import { useEffect } from 'react';
import { isEscapeLayerOpen } from '@/components/escapeLayer';
import { useCloseSettings } from './useCloseSettings';

/**
 * Escape leaves settings when they are a page of the shell, as it did when they
 * were an overlay.
 *
 * The overlay was a dialog and took Escape through the dialog layer. A page is
 * not a layer, so this listens at the window instead and yields to whatever is
 * open on top: a select list, a confirmation, the search box clearing itself
 * (that one calls preventDefault, so the first Escape empties the search and
 * only the next one leaves).
 */
export function useCloseSettingsOnEscape(enabled: boolean): void {
  const close = useCloseSettings();

  useEffect(() => {
    if (!enabled) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing || event.keyCode === 229) return;
      if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
      if (isEscapeLayerOpen()) return;
      event.preventDefault();
      close();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [enabled, close]);
}
