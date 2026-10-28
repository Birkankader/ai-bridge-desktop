import type { HostAdapter } from './HostAdapter';
import { DesktopAdapter } from './DesktopAdapter';

export type { HostAdapter } from './HostAdapter';
export { DesktopAdapter } from './DesktopAdapter';

/**
 * Singleton instance of the host adapter
 */
let adapterInstance: HostAdapter | null = null;

/**
 * Get the host adapter. Creates it on first use.
 *
 * @returns The adapter instance
 */
export function getAdapter(): HostAdapter {
  if (!adapterInstance) {
    console.log('[HostAdapter] Initializing Desktop adapter');
    adapterInstance = new DesktopAdapter();
  }
  return adapterInstance;
}

/**
 * Reset the adapter instance (useful for testing)
 */
export function resetAdapter(): void {
  adapterInstance = null;
}
