import { useCallback, useEffect } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType } from '@/shared';
import type { SpeechEngine, SpeechModelName, VoiceConfig, VoiceSettings, VoiceState } from './types';

export const VOICE_CONTROL_QUERY_KEY = [MessageType.GET_VOICE_CONTROL];

/** Voice control's choices, state, history and speech engine, kept current by the core's pushes. */
export function useVoiceSettings() {
  const { send, subscribe, isConnected } = useBridgeContext();
  const client = useQueryClient();
  const query = useQuery({
    queryKey: VOICE_CONTROL_QUERY_KEY,
    enabled: isConnected,
    queryFn: () => send<VoiceSettings>(MessageType.GET_VOICE_CONTROL, {}),
    staleTime: Infinity,
  });

  const change = useCallback((patch: (old: VoiceSettings) => VoiceSettings) => {
    client.setQueryData<VoiceSettings>(VOICE_CONTROL_QUERY_KEY, old => (old ? patch(old) : old));
  }, [client]);

  useEffect(() => subscribe(MessageType.VOICE_CONTROL_EVENT, message => {
    const state = message.payload as Partial<VoiceState> | undefined;
    if (state && 'open' in state) change(old => ({ ...old, state: state as VoiceState }));
  }), [subscribe, change]);
  useEffect(() => subscribe(MessageType.SPEECH_ENGINE_STATUS, message => {
    const speech = message.payload as SpeechEngine | undefined;
    if (speech) change(old => ({ ...old, speech }));
  }), [subscribe, change]);

  const save = useCallback(async (patch: Partial<VoiceConfig>) => {
    const saved = await send<VoiceSettings>(MessageType.SAVE_VOICE_CONTROL, { patch });
    client.setQueryData(VOICE_CONTROL_QUERY_KEY, saved);
    return saved;
  }, [send, client]);
  const clearHistory = useCallback(async () => {
    client.setQueryData(VOICE_CONTROL_QUERY_KEY, await send<VoiceSettings>(MessageType.SAVE_VOICE_CONTROL, { clearHistory: true }));
  }, [send, client]);
  // A download takes minutes; its progress and its end come as pushes, its failure in `speech.error`.
  const install = useCallback((model: SpeechModelName) => (
    send(MessageType.INSTALL_SPEECH_ENGINE, { model }, { timeout: 60 * 60 * 1000 }).then(() => undefined, () => undefined)
  ), [send]);
  const remove = useCallback((model?: SpeechModelName) => (
    send(MessageType.REMOVE_SPEECH_ENGINE, model ? { model } : {}).then(() => undefined)
  ), [send]);

  return { data: query.data, error: query.error, save, clearHistory, install, remove };
}
