import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import {
  MessageType,
  type NativeModelList,
  type NativeProviderFile,
  type NativeProviderProfile,
  type NativeReasoningEffort,
} from '@/shared';

export type NativeProviderPatch =
  Partial<Pick<NativeProviderProfile,
    'name' | 'protocol' | 'endpoint' | 'model' | 'requestBudget' | 'contextWindow' | 'compactAt'
    | 'imageInput' | 'commandEnv' | 'credentialSource' | 'environmentVariable' | 'oauth'>>
  & {
    apiKey?: string | null;
    profileId?: string;
    activeProfileId?: string;
    // Null clears each of these.
    reasoningEffort?: NativeReasoningEffort | null;
    headers?: Record<string, string> | null;
    extraBody?: Record<string, unknown> | null;
    sideModel?: string | null;
    summariesUseSideModel?: boolean | null;
    promptCacheKey?: boolean | null;
    embeddingModel?: string | null;
    transcriptionModel?: string | null;
    transcriptionLanguage?: string | null;
  };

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
  /** Adds a profile and answers its id: the file does not name it, but a new one is always the last. */
  const create = async (name: string, fromProfileId?: string) => {
    const profile = await send<NativeProviderFile>(MessageType.CREATE_NATIVE_PROFILE,
      fromProfileId ? { name, fromProfileId } : { name });
    client.setQueryData([MessageType.GET_NATIVE_PROVIDER], profile);
    await settled();
    return profile.profiles[profile.profiles.length - 1]?.id;
  };
  const remove = async (profileId: string) => {
    const profile = await send<NativeProviderFile>(MessageType.DELETE_NATIVE_PROFILE, { profileId });
    client.setQueryData([MessageType.GET_NATIVE_PROVIDER], profile);
    await settled();
  };
  const models = async (profileId: string, refresh = false) => {
    const result = await send<NativeModelList>(MessageType.GET_NATIVE_MODELS,
      refresh ? { profileId, refresh } : { profileId });
    // A list also says what the model can do, and Settings shows where the window comes from.
    if (result.source === 'gateway') {
      await client.invalidateQueries({ queryKey: [MessageType.GET_NATIVE_PROVIDER] });
    }
    return result;
  };
  // The one action that removes a key from the provider file: the core writes it to Windows
  // Credential Manager, reads it back, compares, and only then rewrites the file without it.
  const moveKey = async (profileId: string) => {
    const profile = await send<NativeProviderFile>(MessageType.MOVE_NATIVE_CREDENTIAL, { profileId });
    client.setQueryData([MessageType.GET_NATIVE_PROVIDER], profile);
    await settled();
  };
  // The tokens stay in the core: an answer here holds only where to go and what to type.
  const signIn = (profileId: string, flow: 'browser' | 'device') => send<{
    url?: string; userCode?: string; verificationUri?: string;
  }>(MessageType.SIGN_IN_NATIVE_PROVIDER, { profileId, flow });
  const cancelSignIn = (profileId: string) => send(MessageType.CANCEL_NATIVE_PROVIDER_SIGN_IN, { profileId });
  const signOut = async (profileId: string) => {
    await send(MessageType.SIGN_OUT_NATIVE_PROVIDER, { profileId });
    await settled();
  };
  return {
    ...query,
    update,
    signIn,
    cancelSignIn,
    signOut,
    refresh: settled,
    create,
    remove,
    models,
    moveKey,
    test: (profileId?: string) => profileId
      ? send<{ status: string; message: string }>(MessageType.TEST_NATIVE_PROVIDER, { profileId })
      : send<{ status: string; message: string }>(MessageType.TEST_NATIVE_PROVIDER),
  };
}
