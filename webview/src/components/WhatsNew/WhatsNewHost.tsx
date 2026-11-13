import { Suspense, useEffect, useState } from 'react';
import { topLayerDepth } from '@/components/Dialog';
import { useAppUpdateOrNull } from '@/contexts/AppUpdateContext';
import { WhatsNewDialog } from './WhatsNewDialog';
import { OPEN_WHATS_NEW_EVENT, markWhatsNewSeen, useWhatsNew } from './whatsNewStore';

/**
 * Shows what is new in the running version: once by itself, the first time a window of the new
 * version finds the notes its update left, and again on `openWhatsNew()`. Mounted once in the app
 * shell. It draws nothing while there are no notes for the version that is running.
 */
export function WhatsNewHost() {
  const version = useAppUpdateOrNull()?.currentVersion ?? null;
  const entry = useWhatsNew(version);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    if (!entry || entry.seen) return;
    // Another dialog has the keyboard: the notes wait for the next start, and for the guide's button.
    if (topLayerDepth() > 0) return;
    // Marked before it is drawn, so a second window does not show them too.
    markWhatsNewSeen(entry.version);
    setOpen(true);
  }, [entry]);

  useEffect(() => {
    const show = () => setOpen(true);
    window.addEventListener(OPEN_WHATS_NEW_EVENT, show);
    return () => window.removeEventListener(OPEN_WHATS_NEW_EVENT, show);
  }, []);

  if (!open || !entry) return null;
  return (
    // Its texts load with the guide's catalog; the shell must not wait for them.
    <Suspense fallback={null}>
      <WhatsNewDialog entry={entry} onClose={() => setOpen(false)} />
    </Suspense>
  );
}
