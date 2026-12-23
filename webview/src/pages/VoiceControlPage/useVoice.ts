import { useCallback, useEffect, useRef, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType } from '@/shared';
import { resample } from '../ChatPage/ChatInput/dictation/phrases';
import { encodeWav, SPEECH_SAMPLE_RATE, toBase64 } from '../ChatPage/ChatInput/dictation/wav';
import { ClapDetector } from './clapDetector';
import { LiveVoice } from './liveVoice';
import { openMicrophone } from './microphones';
import { LONG_PAUSE_MS, rmsOf, SHORT_PAUSE_MS, VoiceCutter } from './voiceCutter';

/** 32 ms at 16 kHz: a pause is noticed this fast. */
const CHUNK = 512;
/** Speech that begins this soon after the last may be the rest of its sentence. */
const GOES_ON_MS = 2_000;
/** The microphone closes after this long with nobody speaking, so a forgotten one does not stay open. */
export const SILENT_FOR_MS = 20 * 60 * 1000;

export type MicrophoneProblem = '' | 'denied' | 'no-microphone' | (string & {});

interface Transcript { status: 'ok' | 'error'; text?: string; message?: string; complete?: boolean }

export interface VoiceEvents {
  /** The user began to speak; `live` when it goes to a model that hears it. */
  onBegin(live: boolean): void;
  /** That speech is over, whatever became of it. */
  onOver(): void;
  /** Their words, and when they began to say them and were silent again (`Date.now()`). */
  onWords(text: string, beganAt: number, endedAt: number): void;
  onProblem(message: string): void;
  /** Three claps. `true` when they were for us, so they are not read as words. */
  onClaps(): boolean;
  /** Whether what begins now goes to the live model. */
  toLive(): boolean;
  /** Whether its words must be known before that model answers, because a wake word is set. */
  needsWords(): boolean;
  /** Whether words that are no command may wait for what the user is already saying after them. */
  mayGoOn(): boolean;
  /** Whether the words are the app's own answer, back from the speakers. */
  isEcho(text: string): boolean;
  /** The live model has all of it; `taken` is false when it was not said to the app. */
  onLive(taken: boolean): void;
}

/** One utterance under way: every try to read it carries its number, so a late answer is known. */
interface Utterance {
  id: number;
  beganAt: number;
  /** When its last word was over, once a pause told so. */
  endedAt: number;
  taken: boolean;
  early: Promise<Transcript> | null;
  /** What `early` came to, once it is there. */
  words: Transcript | null;
  live: boolean;
}

/**
 * Listens all the time while [on], and hands over what was said. At a short pause the words are read
 * already, when speech-to-text is there ([reads]): a whole command goes at once; anything else waits
 * for the longer pause, with its words ready by then. Words that are no command, when the user speaks on
 * already, are kept to go with the next ones: they paused inside a sentence. For a live model the sound
 * itself goes to the core as it is spoken.
 */
export function useVoice(on: boolean, reads: boolean, language: string, microphone: string, events: VoiceEvents) {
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
  const readsRef = useRef(reads);
  readsRef.current = reads;
  const guardedRef = useRef(false);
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
    let utterance: Utterance = { id: 0, beganAt: 0, endedAt: 0, taken: true, early: null, words: null, live: false };
    /** The live utterance that ended last: late words are only ever its. */
    let ended = 0;
    const live = new LiveVoice(
      audio => send<{ taken: boolean }>(MessageType.SEND_VOICE_AUDIO, { ...audio }),
      failure => { if (mountedRef.current) eventsRef.current.onProblem(failure instanceof Error ? failure.message : String(failure)); },
    );
    /** Words are handed over in the order they were said. */
    let order = Promise.resolve();

    /** Nothing is said any more, unless the user speaks again already: then that one tells its end. */
    const isOver = (from: Utterance) => {
      if (mountedRef.current && utterance === from) eventsRef.current.onOver();
    };

    /** The start of a sentence, waiting for the words the user is saying now. */
    let start: { text: string; beganAt: number; endedAt: number } | null = null;
    /** Nothing came after it: it goes alone. */
    const letGo = () => {
      const words = start;
      start = null;
      if (words && mountedRef.current) eventsRef.current.onWords(words.text, words.beganAt, words.endedAt);
    };

    const take = (from: Utterance, transcript: Transcript) => {
      if (from.taken || !mountedRef.current) return;
      from.taken = true;
      const text = transcript.status === 'ok' ? transcript.text?.trim() ?? '' : '';
      const { mayGoOn, isEcho } = eventsRef.current;
      const goesOn = Boolean(text) && !transcript.complete && !isEcho(text);
      const speaksOn = utterance !== from && !utterance.taken && !utterance.live && utterance.beganAt - from.endedAt < GOES_ON_MS;
      if (goesOn && !start && speaksOn && mayGoOn()) {
        start = { text, beganAt: from.beganAt, endedAt: from.endedAt };
        return;
      }
      const before = goesOn ? start : null;
      if (before) start = null;
      else letGo();
      if (transcript.status === 'error') eventsRef.current.onProblem(transcript.message ?? '');
      else if (text) eventsRef.current.onWords(before ? `${before.text} ${text}` : text, before?.beganAt ?? from.beganAt, from.endedAt);
      isOver(from);
    };

    /** The live model may answer now. It is told the words too, when they are known. */
    const finish = async (from: Utterance, reading: Promise<Transcript> | null) => {
      const known = from.words ?? (reading && eventsRef.current.needsWords() ? await reading : null);
      if (utterance !== from && utterance.live) {
        // The core has the sound of the next speech by now, so only the words of this one are left.
        const late = known ?? await reading;
        const words = late?.status === 'ok' ? late.text?.trim() : '';
        if (words && mountedRef.current) eventsRef.current.onWords(words, from.beganAt, from.endedAt);
        return;
      }
      const text = known?.status === 'ok' ? known.text?.trim() ?? '' : undefined;
      if (text === '' || (text && eventsRef.current.isEcho(text))) live.drop();
      else {
        if (text === undefined) {
          void reading?.then(late => {
            const words = late.status === 'ok' ? late.text?.trim() : '';
            if (words && ended === from.id) live.words(words);
          });
        }
        const taken = await live.end(text, from.beganAt);
        if (mountedRef.current) eventsRef.current.onLive(taken);
      }
      isOver(from);
    };

    const open = async (rate: number) => {
      const samplesOf = (samples: Float32Array) => resample(samples, rate, SPEECH_SAMPLE_RATE);
      let lastSpeech = Date.now();
      const cutter = new VoiceCutter(rate, {
        onBegin() {
          lastSpeech = Date.now();
          nextId.current += 1;
          utterance = { id: nextId.current, beganAt: Date.now(), endedAt: 0, taken: false, early: null, words: null, live: eventsRef.current.toLive() };
          if (utterance.live) live.begin();
          setSpeaking(true);
          eventsRef.current.onBegin(utterance.live);
        },
        onSound(samples) {
          if (utterance.live && !utterance.taken) live.push(samplesOf(samples));
        },
        onPause(samples) {
          utterance.endedAt = Date.now() - SHORT_PAUSE_MS;
          if (!readsRef.current) return;
          const mine = utterance;
          const early = read(samplesOf(samples));
          mine.early = early;
          void early.then(transcript => {
            if (mine.early === early) mine.words = transcript;
            // Speech that went on makes these words only a part.
            if (!mountedRef.current || mine.early !== early || mine.taken || !transcript.complete || utterance !== mine) return;
            if (mine.live) live.drop();
            order = order.then(() => take(mine, transcript));
            cutter.drop();
            setSpeaking(false);
          });
        },
        onResume() {
          utterance.early = null;
          utterance.words = null;
          utterance.endedAt = 0;
        },
        onEnd(samples) {
          lastSpeech = Date.now();
          setSpeaking(false);
          const mine = utterance;
          if (mine.taken) return;
          // No pause came first when the key was let go or the speech was too long.
          mine.endedAt ||= Date.now() - (heldRef.current ? 0 : LONG_PAUSE_MS);
          if (!samples) {
            mine.taken = true;
            letGo();
            if (mine.live) live.drop();
            eventsRef.current.onOver();
            return;
          }
          const words = mine.early ?? (readsRef.current ? read(samplesOf(samples)) : null);
          if (mine.live) {
            mine.taken = true;
            ended = mine.id;
            order = order.then(() => finish(mine, words));
          } else if (words) order = order.then(async () => take(mine, await words));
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
        if (utterance.live && !utterance.taken) live.drop();
        utterance.taken = true;
        start = null;
        eventsRef.current.onOver();
        cutter.drop();
        setSpeaking(false);
      });
      if (heldRef.current) cutter.hold();
      cutter.guard(guardedRef.current);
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
        if (utterance.live && !utterance.taken) live.drop();
        utterance.taken = true;
        letGo();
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
  }, [listening, read, microphone, send]);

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

  /** The app speaks, or is done: its own voice must not count as the user's. */
  const guard = useCallback((speaks: boolean) => {
    guardedRef.current = speaks;
    cutterRef.current?.guard(speaks);
  }, []);

  return { level, speaking, reading: reading > 0, problem, device, asleep, held, wakeUp: useCallback(() => setAsleep(false), []), hold, release, guard };
}
