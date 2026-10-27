import { useSettings } from '@/contexts/SettingsContext';
import type { SettingKey } from '@/types/settings';

type NumberKey = SettingKey.FONT_SIZE | SettingKey.LINE_HEIGHT | SettingKey.AUTO_SCROLL_THRESHOLD;

interface NumberSettingInputProps {
  settingKey: NumberKey;
  fallback: number;
  min: number;
  max: number;
  step: number;
  /** Shown while the project scope leaves the value to the global one. */
  notSetPlaceholder: string;
  ariaLabel: string;
  /** Turns the typed text into the value to store; null skips the keystroke. */
  parse: (text: string) => number | null;
  className: string;
}

/**
 * A number input that saves as it is typed. Emptying it at project scope
 * removes the project's value, so the global one applies again.
 */
export function NumberSettingInput(props: NumberSettingInputProps) {
  const { settingKey, fallback, min, max, step, notSetPlaceholder, ariaLabel, parse, className } = props;
  const { scopeSettings, updateSetting, scope, resetToGlobal } = useSettings();
  const raw = scopeSettings[settingKey] as number | undefined;
  const isNotSet = raw === undefined && scope === 'project';

  return (
    <input
      type="number"
      min={min}
      max={max}
      step={step}
      value={isNotSet ? '' : (raw ?? fallback)}
      placeholder={isNotSet ? notSetPlaceholder : undefined}
      aria-label={ariaLabel}
      onChange={(e) => {
        if (e.target.value === '') {
          if (scope === 'project') void resetToGlobal(settingKey);
          return;
        }
        const parsed = parse(e.target.value);
        if (parsed !== null) void updateSetting(settingKey, parsed);
      }}
      className={`${className} bg-surface-overlay border border-border-default rounded-lg px-3 py-1.5 text-sm ${
        isNotSet ? 'text-text-tertiary italic' : 'text-text-primary'
      }`}
    />
  );
}
