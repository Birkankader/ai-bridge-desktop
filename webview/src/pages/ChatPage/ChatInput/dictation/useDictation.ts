import { useCallback, useEffect, useRef, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, type NativeProviderFile, type NativeProviderProfile } from '@/shared';
import { openMicrophone, type OpenMicrophone } from './microphone';
import type { VoiceSettings } from '@/pages/VoiceControlPage/types';
import { encodeWav, toBase64 } from './wav';

/**
 * `listening`: the microphone is open and each phrase goes to the model as the speaker pauses.
 * `transcribing`: listening has stopped and the last phrases are still on their way.
 */
export type DictationState = 'idle' | 'listening' | 'transcribing';

/** Listening stops by itself after this long, so a forgotten microphone does not stay open. */
export const MAX_LISTENING_MS = 30 * 60 * 1000;
/** A phrase waits this long for its words: a busy gateway can take a while. */
const TRANSCRIBE_TIMEOUT_MS = 120_000;

interface TranscribeAnswer {
  status: 'ok' | 'error';
  text?: string;
  message?: string;
}

/**
 * The profile whose speech-to-text model the microphone uses: the chat's own profile when it names
 * one, else the active profile, else the first that does. `undefined` when none does, and there is
 * no microphone.
 */
export function speechProfile(
  profiles: readonly NativeProviderProfile[],
  chatProfileId: string | undefined,
  activeProfileId: string | undefined,
): NativeProviderProfile | undefined {
  const names = (profile: NativeProviderProfile | undefined) =>
    profile && typeof profile.transcriptionModel === 'string' && profile.transcriptionModel.trim() !== '' ? profile : undefined;
  return names(profiles.find(profile => profile.id === chatProfileId))
    ?? names(profiles.find(profile => profile.id === activeProfileId))
    ?? profiles.find(profile => names(profile));
}

/** Whether this web view can listen at all: a paired device on plain HTTP cannot. */
function canListen(): boolean {
  return typeof navigator !== 'undefined'
    && typeof navigator.mediaDevices?.getUserMedia === 'function'
    && typeof AudioContext !== 'undefined';
}

/**
 * Listens and hands each phrase's words to [onText], in the order they were spoken. A tap opens the
 * microphone and it stays open: every pause after speech sends what was said to the profile's
 * speech-to-text model while listening goes on. The next tap (or [stop]) closes it; what was being
 * said then still goes. [level] (0…1) follows the microphone, so a muted or wrong input shows at once.
 * With no profile that has one, the speech engine on this computer reads them, once the user
 * downloaded it for voice control. A failed request stops listening, so one broken setting does not fail every phrase after it.
 */
export function useDictation(onText: (text: string) => void, chatProfileId?: string) {
  const { send, isConnected } = useBridgeContext();
  const providers = useQuery({
    queryKey: [MessageType.GET_NATIVE_PROVIDER],
    enabled: isConnected,
    queryFn: () => send<NativeProviderFile>(MessageType.GET_NATIVE_PROVIDER),
    staleTime: 30_000,
  });
  const profile = speechProfile(providers.data?.profiles ?? [], chatProfileId, providers.data?.activeProfileId);
  // With no provider's model, the speech engine voice control downloaded reads the phrases.
  const local = useQuery({
    queryKey: [MessageType.GET_VOICE_CONTROL],
    enabled: isConnected && providers.isSuccess && profile === undefined,
    queryFn: () => send<VoiceSettings>(MessageType.GET_VOICE_CONTROL, {}),
    staleTime: 30_000,
  }).data;
  const localModel = profile ? undefined
    : local?.speech?.models.find(model => model.name === local.state.speechModel && model.installed)?.name;
  const available = (profile !== undefined || localModel !== undefined) && canListen();

  const [listening, setListening] = useState(false);
  const [pending, setPending] = useState(0);
  const [error, setError] = useState('');
  const [level, setLevel] = useState(0);
  const microphoneRef = useRef<OpenMicrophone | null>(null);
  const openingRef = useRef(false);
  const limitRef = useRef<number | null>(null);
  const queueRef = useRef<Promise<void>>(Promise.resolve());
  const onTextRef = useRef(onText);
  onTextRef.current = onText;
  const profileIdRef = useRef(profile?.id);
  profileIdRef.current = profile?.id;
  const mountedRef = useRef(true);

  const stop = useCallback(() => {
    if (limitRef.current !== null) {
      window.clearTimeout(limitRef.current);
      limitRef.current = null;
    }
    const microphone = microphoneRef.current;
    microphoneRef.current = null;
    microphone?.stop();
    if (mountedRef.current) {
      setListening(false);
      setLevel(0);
    }
  }, []);

  /** One phrase, after the ones before it. */
  const transcribe = useCallback((samples: Float32Array) => {
    if (!mountedRef.current) return;
    const audio = toBase64(encodeWav(samples));
    if (mountedRef.current) setPending(count => count + 1);
    queueRef.current = queueRef.current.then(async () => {
      try {
        const answer = await send<TranscribeAnswer>(MessageType.TRANSCRIBE_AUDIO, {
          audio,
          mimeType: 'audio/wav',
          ...(profileIdRef.current ? { profileId: profileIdRef.current } : {}),
        }, { timeout: TRANSCRIBE_TIMEOUT_MS });
        if (!mountedRef.current) return;
        if (answer.status === 'ok') {
          const text = (answer.text ?? '').trim();
          if (text) onTextRef.current(text);
        } else {
          setError(answer.message ?? '');
          stop();
        }
      } catch (failure) {
        if (!mountedRef.current) return;
        setError(failure instanceof Error ? failure.message : String(failure));
        stop();
      } finally {
        if (mountedRef.current) setPending(count => count - 1);
      }
    });
  }, [send, stop]);

  const start = useCallback(async () => {
    if (!available || microphoneRef.current || openingRef.current) return;
    openingRef.current = true;
    setError('');
    try {
      const microphone = await openMicrophone(
        next => { if (mountedRef.current) setLevel(next); },
        transcribe,
      );
      if (!mountedRef.current) {
        microphone.stop();
        return;
      }
      microphoneRef.current = microphone;
      limitRef.current = window.setTimeout(stop, MAX_LISTENING_MS);
      setListening(true);
    } catch (failure) {
      const name = failure instanceof DOMException ? failure.name : '';
      const message = failure instanceof Error ? failure.message : String(failure);
      console.warn('[Dictation] the microphone could not be opened:', name, message);
      setError(name === 'NotAllowedError' || name === 'SecurityError' ? 'denied'
        : name === 'NotFoundError' || name === 'OverconstrainedError' ? 'no-microphone'
        : `${name || 'Error'}: ${message}`);
    } finally {
      openingRef.current = false;
    }
  }, [available, stop, transcribe]);

  const toggle = useCallback(() => {
    if (microphoneRef.current) stop();
    else void start();
  }, [start, stop]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (limitRef.current !== null) window.clearTimeout(limitRef.current);
      microphoneRef.current?.stop();
      microphoneRef.current = null;
    };
  }, []);

  const state: DictationState = listening ? 'listening' : pending > 0 ? 'transcribing' : 'idle';
  return {
    available,
    state,
    /** Phrases sent and not answered yet, while listening as well. */
    pending,
    level,
    error,
    clearError: useCallback(() => setError(''), []),
    toggle,
    start,
    stop,
    model: profile?.transcriptionModel ?? (localModel === 'turkish' ? 'ufakzeka-kulak' : localModel && `Whisper ${localModel}`),
  };
}
