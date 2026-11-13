import { useSettings } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { SettingRow } from '../common';

export const CHILD_CONCURRENCY_MIN = 1;
export const CHILD_CONCURRENCY_MAX = 8;
const CHOICES = Array.from({ length: CHILD_CONCURRENCY_MAX - CHILD_CONCURRENCY_MIN + 1 }, (_, index) => index + CHILD_CONCURRENCY_MIN);

/**
 * How many child agents of one built-in chat's run work at once; the rest wait on the task board.
 * Only the global file counts, so a repository cannot widen it. A run keeps the number it started
 * with, so a change applies from the next run.
 */
export function NativeChildConcurrencyRow() {
  const { scope, scopeSettings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const stored = scopeSettings[SettingKey.NATIVE_CHILD_CONCURRENCY];
  const value = typeof stored === 'number' && Number.isInteger(stored) && stored >= CHILD_CONCURRENCY_MIN && stored <= CHILD_CONCURRENCY_MAX
    ? stored
    : DEFAULT_SETTINGS[SettingKey.NATIVE_CHILD_CONCURRENCY];
  const label = t('native.childConcurrency');
  return (
    <SettingRow
      label={label}
      description={scope === 'project'
        ? t('native.computerUseGlobalOnly')
        : t('native.childConcurrencyDescription', { value: DEFAULT_SETTINGS[SettingKey.NATIVE_CHILD_CONCURRENCY] })}
    >
      <select
        aria-label={label}
        value={value}
        disabled={scope === 'project'}
        onChange={event => { void updateSetting(SettingKey.NATIVE_CHILD_CONCURRENCY, Number(event.target.value)); }}
        className="w-20 rounded-lg border border-border-control bg-surface-overlay px-3 py-1.5 text-sm text-text-primary disabled:opacity-60"
      >
        {CHOICES.map(choice => <option key={choice} value={choice}>{choice}</option>)}
      </select>
    </SettingRow>
  );
}
