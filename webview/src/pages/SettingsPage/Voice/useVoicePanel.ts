import { useCallback, useState } from 'react';
import type { VoiceConfig } from '@/pages/VoiceControlPage/types';
import { useVoiceSettings } from '@/pages/VoiceControlPage/useVoiceSettings';

/** A settings panel of voice control: the choices, a save that keeps its error, and that error. */
export function useVoicePanel() {
  const voice = useVoiceSettings();
  const [problem, setProblem] = useState('');
  const run = useCallback(async (work: () => Promise<unknown>) => {
    setProblem('');
    try {
      await work();
    } catch (failure) {
      setProblem(failure instanceof Error ? failure.message : String(failure));
    }
  }, []);
  const { save } = voice;
  const set = useCallback((patch: Partial<VoiceConfig>) => void run(() => save(patch)), [run, save]);
  return { ...voice, config: voice.data?.config, problem: problem || (voice.error ? voice.error.message : ''), run, set };
}
