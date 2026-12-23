import { useCallback, useEffect, useRef, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType } from '@/shared';
import { resample } from '../ChatPage/ChatInput/dictation/phrases';
import { encodeWav, SPEECH_SAMPLE_RATE, toBase64 } from '../ChatPage/ChatInput/dictation/wav';
import { ClapDetector } from './clapDetector';
import { openMicrophone } from './microphones';
import { rmsOf, VoiceCutter } from './voiceCutter';

/** 32 ms at 16 kHz: a pause is noticed this fast. */
const CHUNK = 512;
/** The microphone closes after this long with nobody speaking, so a forgotten one does not stay open. */
export const SILENT_FOR_MS = 20 * 60 * 1000;

export type MicrophoneProblem = '' | 'denied' | 'no-microphone' | (string & {});

interface Transcript { status: 'ok' | 'error'; text?: string; message?: string; complete?: boolean }

export interface VoiceEvents {
  /** The user began to speak. */
  onBegin(): void;
  /** Their words, and when they began to say them (`Date.now()`). */
  onWords(text: string, beganAt: number): void;
  onProblem(message: string): void;
  /** Three claps. `true` when they were for us, so they are not read as words. */
  onClaps(): boolean;
}

/** One utterance under way: every try to read it carries its number, so a late answer is known. */
interface Utterance { id: number; beganAt: number; taken: boolean; early: Promise<Transcript> | null }

/**
 * Listens all the time while [on], and hands over what was said. At a short pause the words are read
 * already: a whole command goes at once; anything else waits for the longer pause, with its words
 * ready by then.
 */
export function useVoice(on: boolean, language: string, microphone: string, events: VoiceEvents) {
  const { send } = useBridgeContext();
  const [level, setLevel] = useState(0);
  const [speaking, setSpeaking] = useState(false);
  const [reading, setReading] = useState(0);
  const [problem, setProblem] = useState<MicrophoneProblem>('');
  const [device, setDevice] = useState('');
  const [asleep, setAsleep] = useState(false);
  const [held, setHeld] = useState(false);
  const cutterRef = useRef<VoiceCutter | null>(null);
  const heldRef = useRef(false);
  const eventsRef = useRef(events);
  eventsRef.current = events;
  const languageRef = useRef(language);
  languageRef.current = language;
  const nextId = useRef(0);
  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => { mountedRef.current = false; };
  }, []);

  const read = useCallback(async (samples: Float32Array): Promise<Transcript> => {
    setReading(count => count + 1);
    try {
      return await send<Transcript>(MessageType.TRANSCRIBE_AUDIO, {
        audio: toBase64(encodeWav(samples)),
        mimeType: 'audio/wav',
        voiceControl: true,
        language: languageRef.current,
      }, { timeout: 70_000 });
    } catch (failure) {
      return { status: 'error', message: failure instanceof Error ? failure.message : String(failure) };
    } finally {
      setReading(count => count - 1);
    }
  }, [send]);

  const listening = (on && !asleep) || held;
  useEffect(() => {
    if (!listening) return undefined;
    let over = false;
    let close = () => { over = true; };
    let utterance: Utterance = { id: 0, beganAt: 0, taken: true, early: null };
    /** Words are handed over in the order they were said. */
    let order = Promise.resolve();

    const take = (from: Utterance, transcript: Transcript) => {
      if (from.taken || !mountedRef.current) return;
      from.taken = true;
      if (transcript.status === 'error') eventsRef.current.onProblem(transcript.message ?? '');
      else if (transcript.text?.trim()) eventsRef.current.onWords(transcript.text.trim(), from.beganAt);
    };

    const open = async (rate: number) => {
      const samplesOf = (samples: Float32Array) => resample(samples, rate, SPEECH_SAMPLE_RATE);
      let lastSpeech = Date.now();
      const cutter = new VoiceCutter(rate, {
        onBegin() {
          lastSpeech = Date.now();
          nextId.current += 1;
          utterance = { id: nextId.current, beganAt: Date.now(), taken: false, early: null };
          setSpeaking(true);
          eventsRef.current.onBegin();
        },
        onPause(samples) {
          const mine = utterance;
          const early = read(samplesOf(samples));
          mine.early = early;
          void early.then(transcript => {
            // Speech that went on makes these words only a part.
            if (!mountedRef.current || mine.early !== early || mine.taken || !transcript.complete || utterance !== mine) return;
            order = order.then(() => take(mine, transcript));
            cutter.drop();
            setSpeaking(false);
          });
        },
        onResume() {
          utterance.early = null;
        },
        onEnd(samples) {
          lastSpeech = Date.now();
          setSpeaking(false);
          const mine = utterance;
          if (mine.taken || !samples) return;
          const words = mine.early ?? read(samplesOf(samples));
          order = order.then(async () => take(mine, await words));
        },
      });
      return { cutter, quietFor: () => Date.now() - lastSpeech };
    };

    void (async () => {
      let stream: MediaStream;
      try {
        stream = await openMicrophone(microphone);
      } catch (failure) {
        if (over) return;
        const name = failure instanceof DOMException ? failure.name : '';
        setProblem(name === 'NotAllowedError' || name === 'SecurityError' ? 'denied'
          : name === 'NotFoundError' || name === 'OverconstrainedError' ? 'no-microphone'
          : failure instanceof Error ? failure.message : String(failure));
        return;
      }
      if (over) {
        stream.getTracks().forEach(track => track.stop());
        return;
      }
      setProblem('');
      setDevice(stream.getAudioTracks()[0]?.label ?? '');
      let context: AudioContext;
      try {
        context = new AudioContext({ sampleRate: SPEECH_SAMPLE_RATE });
      } catch {
        context = new AudioContext();
      }
      const { cutter, quietFor } = await open(context.sampleRate);
      cutterRef.current = cutter;
      const claps = new ClapDetector(context.sampleRate, () => {
        if (!eventsRef.current.onClaps()) return;
        utterance.taken = true;
        cutter.drop();
        setSpeaking(false);
      });
      if (heldRef.current) cutter.hold();
      const source = context.createMediaStreamSource(stream);
      // Deprecated in favour of AudioWorklet, which the page's content policy would have to allow
      // (`dictation/microphone.ts` says the same). It goes on while the window is in the background.
      const processor = context.createScriptProcessor(CHUNK, 1, 1);
      const silent = context.createGain();
      silent.gain.value = 0;
      source.connect(processor);
      processor.connect(silent);
      silent.connect(context.destination);
      let shown = 0;
      processor.onaudioprocess = event => {
        const chunk = new Float32Array(event.inputBuffer.getChannelData(0));
        claps.push(chunk);
        cutter.push(chunk);
        const now = performance.now();
        if (now - shown > 60) {
          shown = now;
          setLevel(Math.min(1, rmsOf(chunk) * 9));
        }
        if (quietFor() > SILENT_FOR_MS) setAsleep(true);
      };
      // The microphone was unplugged.
      stream.getAudioTracks()[0]?.addEventListener('ended', () => { if (!over) setProblem('no-microphone'); });
      close = () => {
        over = true;
        processor.onaudioprocess = null;
        source.disconnect();
        processor.disconnect();
        silent.disconnect();
        stream.getTracks().forEach(track => track.stop());
        void context.close().catch(() => undefined);
        cutterRef.current = null;
        setLevel(0);
        setSpeaking(false);
      };
      if (over) close();
      else if (context.state === 'suspended') await context.resume().catch(() => undefined);
    })();
    return () => close();
  }, [listening, read, microphone]);

  /** The key is held: listen now, until it is let go. */
  const hold = useCallback(() => {
    heldRef.current = true;
    setHeld(true);
    setAsleep(false);
    cutterRef.current?.hold();
  }, []);
  const release = useCallback(() => {
    heldRef.current = false;
    cutterRef.current?.release();
    // A muted microphone closes at once; the words of the last utterance still come.
    setHeld(false);
  }, []);

  return { level, speaking, reading: reading > 0, problem, device, asleep, held, wakeUp: useCallback(() => setAsleep(false), []), hold, release };
}
