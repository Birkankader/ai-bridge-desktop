import type { ReactNode } from 'react';
import { isRemotePage } from '@/config/environment';
import type { VoiceConfig, VoiceSettings } from '@/pages/VoiceControlPage/types';
import { SettingRow } from '../common';
import { useVoicePanel } from './useVoicePanel';

interface VoiceChoices {
  config: VoiceConfig;
  data: VoiceSettings;
  set: (patch: Partial<VoiceConfig>) => void;
}

interface Props {
  label: string;
  /** What it does; a function where that depends on what is chosen. */
  description?: ReactNode | ((choices: VoiceChoices) => ReactNode);
  stacked?: boolean;
  children: (choices: VoiceChoices) => ReactNode;
}

/** What a row says of itself, and under it why the choice could not be saved. */
export function AboutRow({ children, problem }: { children?: ReactNode; problem?: string }) {
  return <>{children}{problem && <span role="alert" className="block text-state-error-fg">{problem}</span>}</>;
}

/** Voice control is set up on the computer it runs on: a paired device reads these choices and changes none. */
export function OnComputer({ children }: { children: ReactNode }) {
  return isRemotePage() ? <fieldset disabled className="m-0 min-w-0 border-0 p-0">{children}</fieldset> : <>{children}</>;
}

/**
 * One choice of voice control as a row of its own, so it stands on the page and among search
 * results alike. It says itself when it could not be saved; that the choices could not be read at
 * all is the first row's to say (`VoiceOpenRow`), so nothing is drawn here until they are.
 */
export function VoiceSetting({ label, description, stacked, children }: Props) {
  const { data, config, saveProblem, set } = useVoicePanel();
  if (!data || !config) return null;
  const choices = { config, data, set };
  const about = typeof description === 'function' ? description(choices) : description;
  return (
    <SettingRow label={label} stacked={stacked} description={<AboutRow problem={saveProblem}>{about}</AboutRow>}>
      <OnComputer>{children(choices)}</OnComputer>
    </SettingRow>
  );
}
