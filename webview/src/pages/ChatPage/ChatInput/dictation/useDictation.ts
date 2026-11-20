import { useCallback, useEffect, useRef, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { MessageType, type NativeProviderFile, type NativeProviderProfile } from '@/shared';
import { createSilenceWatch } from './silence';
import { blobToSpeechWav, toBase64 } from './wav';

export type DictationState = 'idle' | 'recording' | 'transcribing';

/** How often the level is read: for the meter, and to notice that the speaker stopped. */
const METER_INTERVAL_MS = 50;

/** A recording stops by itself after this long, so one request stays well under the 25 MB limit. */
export const MAX_RECORDING_MS = 5 * 60 * 1000;
/** A request waits this long for the words: a long recording on a busy gateway takes a while. */
const TRANSCRIBE_TIMEOUT_MS = 200_000;

interface TranscribeAnswer {
  status: 'ok' | 'error';
  text?: string;
  message?: string;
}

/**
 * The profile whose speech-to-text model the microphone uses: the chat's own profile when it names
 * one, else the active profile, else the first that does. `undefined` when none does, and the
 * composer shows no microphone.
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

/** Whether this web view can record at all: a paired device on plain HTTP cannot. */
function canRecord(): boolean {
  return typeof navigator !== 'undefined'
    && typeof navigator.mediaDevices?.getUserMedia === 'function'
    && typeof MediaRecorder !== 'undefined'
    && typeof AudioContext !== 'undefined';
}

/**
 * Records speech and hands its words to [onText]. A tap starts; the recording ends when the speaker
 * has been quiet for a moment after speaking (see `silence.ts`), or at the next tap, and goes to the
 * profile's speech-to-text model. Escape-style [cancel] throws the recording away.
 * While recording, [level] (0…1) follows the microphone, so a muted or wrong input shows at once.
 */
export function useDictation(onText: (text: string) => void) {
  const { send, isConnected } = useBridgeContext();
  const { nativeModel, nativeModelChoice } = useChatStreamContext();
  const providers = useQuery({
    queryKey: [MessageType.GET_NATIVE_PROVIDER],
    enabled: isConnected,
    queryFn: () => send<NativeProviderFile>(MessageType.GET_NATIVE_PROVIDER),
    staleTime: 30_000,
  });
  const profile = speechProfile(
    providers.data?.profiles ?? [],
    nativeModelChoice?.profileId ?? nativeModel?.profileId,
    providers.data?.activeProfileId,
  );
  const available = profile !== undefined && canRecord();

  const [state, setState] = useState<DictationState>('idle');
  const [error, setError] = useState('');
  const [level, setLevel] = useState(0);
  const recorderRef = useRef<MediaRecorder | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const chunksRef = useRef<Blob[]>([]);
  const discardRef = useRef(false);
  const meterRef = useRef<{ context: AudioContext; timer: number } | null>(null);
  const limitRef = useRef<number | null>(null);
  const onTextRef = useRef(onText);
  onTextRef.current = onText;
  const profileIdRef = useRef(profile?.id);
  profileIdRef.current = profile?.id;
  const mountedRef = useRef(true);

  const release = useCallback(() => {
    if (limitRef.current !== null) {
      window.clearTimeout(limitRef.current);
      limitRef.current = null;
    }
    if (meterRef.current) {
      window.clearInterval(meterRef.current.timer);
      void meterRef.current.context.close().catch(() => undefined);
      meterRef.current = null;
    }
    streamRef.current?.getTracks().forEach(track => track.stop());
    streamRef.current = null;
    if (mountedRef.current) setLevel(0);
  }, []);

  const transcribe = useCallback(async (blob: Blob) => {
    try {
      const wav = await blobToSpeechWav(blob);
      const answer = await send<TranscribeAnswer>(MessageType.TRANSCRIBE_AUDIO, {
        audio: toBase64(wav),
        mimeType: 'audio/wav',
        ...(profileIdRef.current ? { profileId: profileIdRef.current } : {}),
      }, { timeout: TRANSCRIBE_TIMEOUT_MS });
      if (!mountedRef.current) return;
      if (answer.status === 'ok') {
        const text = (answer.text ?? '').trim();
        if (text) onTextRef.current(text);
      } else {
        setError(answer.message ?? '');
      }
    } catch (failure) {
      if (mountedRef.current) setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      if (mountedRef.current) setState('idle');
    }
  }, [send]);

  const stop = useCallback(() => {
    const recorder = recorderRef.current;
    if (recorder && recorder.state !== 'inactive') recorder.stop();
  }, []);

  const cancel = useCallback(() => {
    discardRef.current = true;
    stop();
  }, [stop]);

  const start = useCallback(async () => {
    if (!available || recorderRef.current) return;
    setError('');
    let stream: MediaStream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true } });
    } catch (failure) {
      const name = failure instanceof DOMException ? failure.name : '';
      console.warn('[Dictation] the microphone could not be opened:', name, failure instanceof Error ? failure.message : String(failure));
      setError(name === 'NotAllowedError' || name === 'SecurityError' ? 'denied'
        : name === 'NotFoundError' || name === 'OverconstrainedError' ? 'no-microphone'
        : `${name || 'Error'}: ${failure instanceof Error ? failure.message : String(failure)}`);
      return;
    }
    if (!mountedRef.current) {
      stream.getTracks().forEach(track => track.stop());
      return;
    }
    streamRef.current = stream;
    const recorder = new MediaRecorder(stream);
    recorderRef.current = recorder;
    chunksRef.current = [];
    discardRef.current = false;
    recorder.ondataavailable = event => { if (event.data.size > 0) chunksRef.current.push(event.data); };
    recorder.onstop = () => {
      recorderRef.current = null;
      release();
      const chunks = chunksRef.current;
      chunksRef.current = [];
      if (discardRef.current || chunks.length === 0) {
        if (mountedRef.current) setState('idle');
        return;
      }
      setState('transcribing');
      void transcribe(new Blob(chunks, { type: recorder.mimeType || 'audio/webm' }));
    };
    try {
      const context = new AudioContext();
      const analyser = context.createAnalyser();
      analyser.fftSize = 512;
      context.createMediaStreamSource(stream).connect(analyser);
      const samples = new Uint8Array(analyser.fftSize);
      const silence = createSilenceWatch();
      // A timer, not animation frames: those pause while the window is in the background, and the
      // recording should still end when the speaker stops.
      const tick = () => {
        analyser.getByteTimeDomainData(samples);
        let peak = 0;
        for (const sample of samples) peak = Math.max(peak, Math.abs(sample - 128));
        const level = Math.min(1, peak / 64);
        setLevel(level);
        if (silence(level, performance.now())) stop();
      };
      meterRef.current = { context, timer: window.setInterval(tick, METER_INTERVAL_MS) };
    } catch {
      // The meter is a help, not a need: recording goes on without it, until the next tap.
    }
    limitRef.current = window.setTimeout(stop, MAX_RECORDING_MS);
    recorder.start(1000);
    setState('recording');
  }, [available, release, stop, transcribe]);

  const toggle = useCallback(() => {
    if (state === 'recording') stop();
    else if (state === 'idle') void start();
  }, [start, state, stop]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      discardRef.current = true;
      const recorder = recorderRef.current;
      if (recorder && recorder.state !== 'inactive') recorder.stop();
      release();
    };
  }, [release]);

  return {
    available,
    state,
    level,
    error,
    clearError: () => setError(''),
    toggle,
    cancel,
    model: profile?.transcriptionModel,
  };
}
