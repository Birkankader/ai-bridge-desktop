import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeProviderFile, type NativeProviderProfile } from '@/shared';

export type NativeProviderPatch =
  Partial<Pick<NativeProviderProfile,
    'name' | 'protocol' | 'endpoint' | 'model' | 'requestBudget' | 'contextWindow'
    | 'imageInput' | 'commandEnv' | 'credentialSource' | 'environmentVariable'>>
  & { apiKey?: string | null; profileId?: string; activeProfileId?: string };

export function useNativeProvider() {
  const { send, isConnected } = useBridge();
  const client = useQueryClient();
  const query = useQuery({ queryKey: [MessageType.GET_NATIVE_PROVIDER], enabled: isConnected,
    queryFn: () => send<NativeProviderFile>(MessageType.GET_NATIVE_PROVIDER), staleTime: 30_000 });
  // Every save changes how a chat's next request resolves (endpoint, model, capability), so the
  // per-chat model view is never left describing the old profile.
  const settled = async () => {
    await client.invalidateQueries({ queryKey: [MessageType.GET_NATIVE_PROVIDER] });
    await client.invalidateQueries({ queryKey: [MessageType.GET_CLI_CONFIG] });
  };
  const update = async (patch: NativeProviderPatch) => {
    // Never put the submitted credential in React Query, SettingsContext or localStorage.
    const profile = await send<NativeProviderFile>(MessageType.UPDATE_NATIVE_PROVIDER, patch);
    client.setQueryData([MessageType.GET_NATIVE_PROVIDER], profile);
    // A non-secret revision for callers that must drop results tied to the old
    // profile: rotating a stored key can leave every visible field unchanged, but
    // a refetch still advances `dataUpdatedAt`.
    await settled();
  };
  const create = async (name: string, fromProfileId?: string) => {
    const profile = await send<NativeProviderFile>(MessageType.CREATE_NATIVE_PROFILE,
      fromProfileId ? { name, fromProfileId } : { name });
    client.setQueryData([MessageType.GET_NATIVE_PROVIDER], profile);
    await settled();
  };
  const remove = async (profileId: string) => {
    const profile = await send<NativeProviderFile>(MessageType.DELETE_NATIVE_PROFILE, { profileId });
    client.setQueryData([MessageType.GET_NATIVE_PROVIDER], profile);
    await settled();
  };
  const models = async (profileId: string, refresh = false) => {
    const result = await send<{ models: string[] }>(MessageType.GET_NATIVE_MODELS,
      refresh ? { profileId, refresh } : { profileId });
    return result.models;
  };
  // The one action that removes a key from the provider file: the core writes it to Windows
  // Credential Manager, reads it back, compares, and only then rewrites the file without it.
  const moveKey = async (profileId: string) => {
    const profile = await send<NativeProviderFile>(MessageType.MOVE_NATIVE_CREDENTIAL, { profileId });
    client.setQueryData([MessageType.GET_NATIVE_PROVIDER], profile);
    await settled();
  };
  return {
    ...query,
    update,
    create,
    remove,
    models,
    moveKey,
    test: (profileId?: string) => profileId
      ? send<{ status: string; message: string }>(MessageType.TEST_NATIVE_PROVIDER, { profileId })
      : send<{ status: string; message: string }>(MessageType.TEST_NATIVE_PROVIDER),
  };
}
