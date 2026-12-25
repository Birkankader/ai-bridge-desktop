import { useCallback, useEffect } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType } from '@/shared';
import type { SpeechEngine, SpeechModelName, VoiceConfig, VoiceSettings, VoiceState } from './types';

export const VOICE_CONTROL_QUERY_KEY = [MessageType.GET_VOICE_CONTROL];

/**
 * That another program holds the shortcut is told only in the answer to the save that chose it. It
 * stays true while the keys are the same ones, so an answer that says nothing of it does not end it.
 */
const keepShortcutError = (old: VoiceSettings | undefined, now: VoiceSettings): VoiceSettings => (
  old?.shortcutError && !now.shortcutError && old.config.shortcut === now.config.shortcut
    ? { ...now, shortcutError: old.shortcutError } : now
);

/** Voice control's choices, state, history and speech engine, kept current by the core's pushes. */
export function useVoiceSettings() {
  const { send, subscribe, isConnected } = useBridgeContext();
  const client = useQueryClient();
  const query = useQuery({
    queryKey: VOICE_CONTROL_QUERY_KEY,
    enabled: isConnected,
    queryFn: async () => keepShortcutError(
      client.getQueryData<VoiceSettings>(VOICE_CONTROL_QUERY_KEY), await send<VoiceSettings>(MessageType.GET_VOICE_CONTROL, {}),
    ),
    staleTime: Infinity,
    // The core's pushes are heard only while something shows them, so whatever opens asks again.
    refetchOnMount: 'always',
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

  // A question asked before the save must not bring the old choices back with its answer.
  const keep = useCallback(async (saved: VoiceSettings) => {
    await client.cancelQueries({ queryKey: VOICE_CONTROL_QUERY_KEY });
    client.setQueryData<VoiceSettings>(VOICE_CONTROL_QUERY_KEY, saved);
  }, [client]);
  const save = useCallback(async (patch: Partial<VoiceConfig>) => {
    const saved = await send<VoiceSettings>(MessageType.SAVE_VOICE_CONTROL, { patch });
    await keep('shortcut' in patch ? saved : keepShortcutError(client.getQueryData<VoiceSettings>(VOICE_CONTROL_QUERY_KEY), saved));
    return saved;
  }, [send, client, keep]);
  // A list is saved whole, and voice control adds to it by itself: it is built from the one there is now.
  const edit = useCallback(async (change: (now: VoiceConfig) => Partial<VoiceConfig>) => {
    const { config } = await send<VoiceSettings>(MessageType.GET_VOICE_CONTROL, {});
    return save(change(config));
  }, [send, save]);
  const clearHistory = useCallback(async () => {
    await keep(await send<VoiceSettings>(MessageType.SAVE_VOICE_CONTROL, { clearHistory: true }));
  }, [send, keep]);
  // A download takes minutes; its progress and its end come as pushes, its failure in `speech.error`. Answers whether it worked.
  const install = useCallback((model: SpeechModelName) => (
    send(MessageType.INSTALL_SPEECH_ENGINE, { model }, { timeout: 60 * 60 * 1000 }).then(() => true, () => false)
  ), [send]);
  const remove = useCallback((model?: SpeechModelName) => (
    send(MessageType.REMOVE_SPEECH_ENGINE, model ? { model } : {}).then(() => undefined)
  ), [send]);

  return { data: query.data, error: query.error, save, edit, clearHistory, install, remove };
}
