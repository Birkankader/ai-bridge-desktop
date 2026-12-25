import { useCallback, useState } from 'react';
import type { VoiceConfig } from '@/pages/VoiceControlPage/types';
import { useVoiceSettings } from '@/pages/VoiceControlPage/useVoiceSettings';

const words = (failure: unknown) => (failure instanceof Error ? failure.message : String(failure));

/**
 * What a settings row or panel of voice control needs: the choices, a save that keeps its own error
 * (`saveProblem`), and what stopped the choices from being read (`loadProblem`). `problem` is either.
 * `run` answers whether the work went through.
 */
export function useVoicePanel() {
  const voice = useVoiceSettings();
  const [saveProblem, setSaveProblem] = useState('');
  const run = useCallback(async (work: () => Promise<unknown>) => {
    setSaveProblem('');
    try {
      await work();
      return true;
    } catch (failure) {
      setSaveProblem(words(failure));
      return false;
    }
  }, []);
  const { save } = voice;
  const set = useCallback((patch: Partial<VoiceConfig>) => void run(() => save(patch)), [run, save]);
  const loadProblem = voice.error ? words(voice.error) : '';
  return { ...voice, config: voice.data?.config, saveProblem, loadProblem, problem: saveProblem || loadProblem, run, set };
}
