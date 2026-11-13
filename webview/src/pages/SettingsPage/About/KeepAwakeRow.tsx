import { SettingRow } from '../common';
import { useSaveSetting } from '../common/useSaveSetting';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey, type KeepAwake } from '@/types/settings';
import { useTranslation } from '@/i18n';

const OPTIONS: readonly KeepAwake[] = ['whileWorking', 'whileOpen', 'off'];

/**
 * When the core keeps the computer from going to sleep on its own: while any agent's turn runs (the
 * default), while the app is open (what a scheduled message or a paired phone needs), or never.
 * Global only, as whether this computer may sleep is not a repository's to decide; the core takes a
 * change at once.
 */
export function KeepAwakeRow() {
  const { t } = useTranslation('settings');
  const { settings } = useSettings();
  const save = useSaveSetting();
  const stored = settings[SettingKey.KEEP_AWAKE];
  const value: KeepAwake = OPTIONS.includes(stored as KeepAwake)
    ? (stored as KeepAwake)
    : DEFAULT_SETTINGS[SettingKey.KEEP_AWAKE];

  return (
    <SettingRow label={t('general.keepAwake.label')} description={t('general.keepAwake.description')}>
      <select
        aria-label={t('general.keepAwake.label')}
        value={value}
        onChange={(event) => void save(SettingKey.KEEP_AWAKE, event.target.value as KeepAwake)}
        className="rounded border border-border-control bg-surface-raised px-2 py-1 text-sm text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
      >
        {OPTIONS.map((option) => (
          <option key={option} value={option}>
            {t(`general.keepAwake.${option}`)}
          </option>
        ))}
      </select>
    </SettingRow>
  );
}
