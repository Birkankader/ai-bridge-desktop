// webview/src/api/bridge/remoteContent.ts

import { useSyncExternalStore } from 'react';

/**
 * Whether the computer hides what is in the files from this device. The computer decides and does the
 * hiding (`ai-bridge-core/src/remote_content.rs`); the page only says so where text is missing. Told
 * first on the socket, and never taken back while the page is open: to change it, the device is
 * removed on the computer and paired again.
 */
let hidden = false;
const listeners = new Set<() => void>();

export function setRemoteContentHidden(value: boolean): void {
  if (hidden === value) return;
  hidden = value;
  listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

const isHidden = () => hidden;

/** Always false in a window on the computer itself. */
export const useRemoteContentHidden = (): boolean => useSyncExternalStore(subscribe, isHidden);
