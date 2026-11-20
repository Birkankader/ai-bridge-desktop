/** A level (0…1) at or above this counts as speech. */
export const SPEECH_LEVEL = 0.15;
/** A level below this counts as quiet; one between the two is not speech, but it breaks a quiet stretch. */
export const SILENCE_LEVEL = 0.08;
/** This long of quiet after speech ends the recording, so the words are written without a second tap. */
export const SILENCE_MS = 1800;

/**
 * Watches the microphone's level and says when the speaker has stopped: once speech was heard, the
 * first moment the level has stayed below [SILENCE_LEVEL] for [SILENCE_MS]. Quiet before any speech
 * never ends a recording, so a slow start is not cut off.
 */
export function createSilenceWatch(silenceMs = SILENCE_MS) {
  let heard = false;
  let quietSince: number | null = null;
  return (level: number, now: number): boolean => {
    if (level >= SPEECH_LEVEL) {
      heard = true;
      quietSince = null;
      return false;
    }
    if (!heard) return false;
    if (level >= SILENCE_LEVEL) {
      quietSince = null;
      return false;
    }
    if (quietSince === null) quietSince = now;
    return now - quietSince >= silenceMs;
  };
}
