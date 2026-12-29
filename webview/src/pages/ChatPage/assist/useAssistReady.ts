import { useQuery } from '@tanstack/react-query';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, type NativeProviderFile } from '@/shared';

/** The core gives the model 90 seconds, twice when the side model fails; the answer may take a little longer. */
export const ASSIST_TIMEOUT_MS = 190_000;

/** Whether the built-in agent has a model that can be asked something beside a chat. */
export function useAssistReady(enabled: boolean): boolean {
  const { send, isConnected } = useBridgeContext();
  const provider = useQuery({
    queryKey: [MessageType.GET_NATIVE_PROVIDER],
    enabled: enabled && isConnected,
    queryFn: () => send<NativeProviderFile>(MessageType.GET_NATIVE_PROVIDER),
    staleTime: 30_000,
  }).data;
  // A gateway of the user's own may need no key; the one the app came with does.
  return enabled && !!provider?.endpoint && (provider.hasApiKey || provider.endpoint !== provider.defaultEndpoint);
}
