import { useQuery } from '@tanstack/react-query';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { MessageType, type NativeProviderFile } from '@/shared';

/**
 * Whether the built-in agent's next request can carry images: the flag of the profile that request
 * uses. A chat that has not sent anything has no loaded model yet, so it reads the model picked in
 * the composer or the active profile, and the shared query follows a save in Settings. An unknown
 * answer does not block the composer: the send itself refuses when the profile has images off.
 */
export function useNativeImagesEnabled(active: boolean): boolean {
  return useNativeImageInput(active).enabled;
}

/**
 * [useNativeImagesEnabled] with whether the answer is known yet (`known`: the chat's model or the
 * provider file has answered), for a send that is made without the user, which waits for it.
 */
export function useNativeImageInput(active: boolean): { enabled: boolean; known: boolean } {
  const { send, isConnected } = useBridgeContext();
  const { nativeModel, nativeModelChoice } = useChatStreamContext();
  const providers = useQuery({
    queryKey: [MessageType.GET_NATIVE_PROVIDER],
    enabled: active && isConnected,
    queryFn: () => send<NativeProviderFile>(MessageType.GET_NATIVE_PROVIDER),
    staleTime: 30_000,
  });
  const profileId = nativeModelChoice?.profileId ?? nativeModel?.profileId ?? providers.data?.activeProfileId;
  const profile = providers.data?.profiles?.find(candidate => candidate.id === profileId);
  const answer = profile?.imageInput ?? nativeModel?.imageInput;
  return {
    enabled: answer ?? true,
    known: answer !== undefined || providers.isFetched || providers.isError,
  };
}
