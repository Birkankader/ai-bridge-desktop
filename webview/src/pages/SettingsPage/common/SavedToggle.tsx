import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingSaveStatus } from './SettingSaveStatus';
import { useSavedSetting } from './useSavedSetting';

export function SavedToggle({ value, onSave, label, disabled = false }: {
  value: boolean;
  onSave: (value: boolean) => Promise<void>;
  label: string;
  disabled?: boolean;
}) {
  const setting = useSavedSetting(value, onSave, label);
  return <div aria-busy={setting.state === 'saving'}>
    <ToggleSwitch checked={setting.value} onChange={setting.change}
      disabled={disabled || setting.state === 'saving'} ariaLabel={label} />
    <SettingSaveStatus state={setting.state} label={label} onRetry={setting.flush} />
  </div>;
}
