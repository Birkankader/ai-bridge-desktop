import { disconnectBridge } from './Bridge';
import { getLogForwarder } from '../logging';

let installedCleanup: (() => void) | null = null;

/** Close document-owned connections only when this page is being destroyed. */
export function installPageLifecycle(): () => void {
  installedCleanup?.();
  const onPageHide = (event: PageTransitionEvent) => {
    // A cached page can resume with the same React tree. Hiding a tool window
    // or background tab also must not stop an active conversation.
    if (event.persisted) return;
    getLogForwarder()?.dispose();
    disconnectBridge();
  };
  window.addEventListener('pagehide', onPageHide);
  const cleanup = () => {
    window.removeEventListener('pagehide', onPageHide);
    if (installedCleanup === cleanup) installedCleanup = null;
  };
  installedCleanup = cleanup;
  return cleanup;
}
