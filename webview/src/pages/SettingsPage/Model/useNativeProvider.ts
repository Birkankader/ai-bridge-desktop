import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeProviderProfile } from '@/shared';

export function useNativeProvider() {
  const { send, isConnected } = useBridge();
  const client = useQueryClient();
  const query = useQuery({ queryKey: [MessageType.GET_NATIVE_PROVIDER], enabled: isConnected,
    queryFn: () => send<NativeProviderProfile>(MessageType.GET_NATIVE_PROVIDER), staleTime: 30_000 });
  const update = async (patch: Partial<Pick<NativeProviderProfile, 'endpoint' | 'model' | 'requestBudget' | 'contextWindow' | 'imageInput'>> & { apiKey?: string | null }) => {
    // Never put the submitted credential in React Query, SettingsContext or localStorage.
    const profile = await send<NativeProviderProfile>(MessageType.UPDATE_NATIVE_PROVIDER, patch);
    client.setQueryData([MessageType.GET_NATIVE_PROVIDER], profile);
    await client.invalidateQueries({ queryKey: [MessageType.GET_CLI_CONFIG] });
  };
  return { ...query, update, test: () => send<{ status: string; message: string }>(MessageType.TEST_NATIVE_PROVIDER) };
}
