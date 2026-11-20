import { levelOf, PhraseCutter, resample } from './phrases';
import { SPEECH_SAMPLE_RATE } from './wav';

/** Samples per chunk the level and the pauses are judged on: 128 ms at 16 kHz. */
const CHUNK = 2048;

export interface OpenMicrophone {
  /** Stops listening; the phrase under way, if any, still goes to [onPhrase]. */
  stop(): void;
}

/**
 * Opens the microphone and listens until [stop]: [onLevel] follows the voice for the meter and
 * [onPhrase] gets each phrase as 16 kHz mono samples, as soon as the speaker pauses. The samples are
 * read from the audio graph directly, so there is no recorder container to decode and no gap between
 * phrases. An audio callback, unlike a timer or an animation frame, keeps running while the window is
 * in the background, so a phrase still ends when the speaker pauses.
 */
export async function openMicrophone(
  onLevel: (level: number) => void,
  onPhrase: (samples: Float32Array) => void,
): Promise<OpenMicrophone> {
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: { echoCancellation: true, noiseSuppression: true, channelCount: 1 },
  });
  let context: AudioContext;
  try {
    context = new AudioContext({ sampleRate: SPEECH_SAMPLE_RATE });
  } catch {
    // A web view that cannot run the graph at 16 kHz runs it at its own rate; phrases are resampled.
    context = new AudioContext();
  }
  const rate = context.sampleRate;
  const source = context.createMediaStreamSource(stream);
  // ScriptProcessorNode is deprecated in favour of AudioWorklet, which needs a module the page's
  // content security policy would have to allow; it still runs in every web view this app uses.
  const processor = context.createScriptProcessor(CHUNK, 1, 1);
  const silent = context.createGain();
  silent.gain.value = 0;
  source.connect(processor);
  processor.connect(silent);
  silent.connect(context.destination);
  const cutter = new PhraseCutter(rate);
  const hand = (phrase: Float32Array | null) => {
    if (phrase) onPhrase(resample(phrase, rate, SPEECH_SAMPLE_RATE));
  };
  processor.onaudioprocess = event => {
    const chunk = new Float32Array(event.inputBuffer.getChannelData(0));
    const level = levelOf(chunk);
    onLevel(level);
    hand(cutter.push(chunk, level));
  };
  if (context.state === 'suspended') await context.resume().catch(() => undefined);
  let stopped = false;
  return {
    stop() {
      if (stopped) return;
      stopped = true;
      processor.onaudioprocess = null;
      source.disconnect();
      processor.disconnect();
      silent.disconnect();
      stream.getTracks().forEach(track => track.stop());
      void context.close().catch(() => undefined);
      hand(cutter.flush());
    },
  };
}
