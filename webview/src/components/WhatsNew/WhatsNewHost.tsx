import { Suspense, useEffect, useState } from 'react';
import { useAppUpdateOrNull } from '@/contexts/AppUpdateContext';
import { WhatsNewDialog } from './WhatsNewDialog';
import { OPEN_WHATS_NEW_EVENT, markWhatsNewSeen, useWhatsNew } from './whatsNewStore';

/**
 * Shows what is new in the running version on `openWhatsNew()`: from the card an update leaves above
 * the user's name (`RailUpdateCard`), the user menu, the guide or the palette. It never opens by
 * itself. Mounted once in the app shell. It draws nothing while there are no notes for the version
 * that is running.
 */
export function WhatsNewHost() {
  const version = useAppUpdateOrNull()?.currentVersion ?? null;
  const entry = useWhatsNew(version);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    // Read, wherever they were opened from: the card has nothing left to point to, in any window.
    if (open && entry && !entry.seen) markWhatsNewSeen(entry.version);
  }, [open, entry]);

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
