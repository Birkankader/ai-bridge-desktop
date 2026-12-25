import { useSettings } from '@/contexts/SettingsContext';
import type { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

type NumberKey = SettingKey.LINE_HEIGHT | SettingKey.AUTO_SCROLL_THRESHOLD;

interface NumberSettingInputProps {
  settingKey: NumberKey;
  fallback: number;
  min: number;
  max: number;
  step: number;
  ariaLabel: string;
  /** Turns the typed text into the value to store; null skips the keystroke. */
  parse: (text: string) => number | null;
  className: string;
}

/**
 * A number input that saves as it is typed. Emptying it at project scope
 * removes the project's value, so the global one applies again: the field then
 * shows that one in grey.
 */
export function NumberSettingInput(props: NumberSettingInputProps) {
  const { settingKey, fallback, min, max, step, ariaLabel, parse, className } = props;
  const { t } = useTranslation('settings');
  const { settings, scopeSettings, updateSetting, scope, resetToGlobal } = useSettings();
  const raw = scopeSettings[settingKey] as number | undefined;
  const isNotSet = raw === undefined && scope === 'project';

  return (
    <input
      type="number"
      min={min}
      max={max}
      step={step}
      value={isNotSet ? '' : (raw ?? fallback)}
      placeholder={isNotSet ? String(settings[settingKey] ?? fallback) : undefined}
      title={isNotSet ? t('scope.inherit') : undefined}
      aria-label={ariaLabel}
      onChange={(e) => {
        if (e.target.value === '') {
          if (scope === 'project') void resetToGlobal(settingKey);
          return;
        }
        const parsed = parse(e.target.value);
        if (parsed !== null) void updateSetting(settingKey, parsed);
      }}
      className={`${className} bg-surface-overlay border border-border-control rounded-lg px-3 py-1.5 text-sm ${
        isNotSet ? 'text-text-tertiary italic' : 'text-text-primary'
      }`}
    />
  );
}
