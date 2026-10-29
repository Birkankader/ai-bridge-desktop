import { engineCapabilitiesFor } from '@/shared';
import { useChatHarness } from './useChatHarness';

/** Backend catalog capabilities, bounded by the controls this WebView implements. */
export function useEngineCapabilities(advertised?: unknown) {
  return engineCapabilitiesFor(useChatHarness(), advertised);
}
