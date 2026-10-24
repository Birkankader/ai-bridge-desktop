import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingSaveStatus } from './SettingSaveStatus';
import { useSavedSetting } from './useSavedSetting';

export function SavedToggle({ value, onSave, label }: {
  value: boolean;
  onSave: (value: boolean) => Promise<void>;
  label: string;
}) {
  const setting = useSavedSetting(value, onSave, label);
  return <div aria-busy={setting.state === 'saving'}>
    <ToggleSwitch checked={setting.value} onChange={setting.change}
      disabled={setting.state === 'saving'} ariaLabel={label} />
    <SettingSaveStatus state={setting.state} label={label} onRetry={setting.flush} />
  </div>;
}
