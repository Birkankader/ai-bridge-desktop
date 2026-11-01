import { Select } from '@/components/Select';
import { useSettings } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useIsOverriddenByProject } from '@/utils/settingsScope';
import { SettingRow } from '../common';
import { useSavedSetting } from '../common/useSavedSetting';
import { SettingSaveStatus } from '../common/SettingSaveStatus';

/** The root size in px, which every rem in the interface follows. */
const SIZES = [
  { size: 12, label: 'appearance.theme.fontSize.small' },
  { size: 13, label: 'appearance.theme.fontSize.medium' },
  { size: 15, label: 'appearance.theme.fontSize.large' },
] as const;

export function FontSizeRow() {
  const { scope } = useSettings();
  return <FontSizeControl key={scope} />;
}

function FontSizeControl() {
  const { t } = useTranslation('settings');
  const { scopeSettings, scope, updateSettingWithScope, resetToGlobal } = useSettings();
  const isOverridden = useIsOverriddenByProject();
  const label = t('appearance.theme.fontSize.label');
  const stored = scopeSettings[SettingKey.FONT_SIZE];
  const value = stored !== undefined ? String(stored) : scope === 'project' ? 'inherit' : String(DEFAULT_SETTINGS[SettingKey.FONT_SIZE]);
  const saved = useSavedSetting(value, async next => {
    if (next === 'inherit') await resetToGlobal(SettingKey.FONT_SIZE, { throwOnError: true });
    else await updateSettingWithScope(SettingKey.FONT_SIZE, Number(next), scope, { throwOnError: true });
  }, label);
  // A size written by hand or by an older version is shown as it is, not rounded to a choice.
  const isCustom = saved.value !== 'inherit' && !SIZES.some(({ size }) => String(size) === saved.value);
  return <SettingRow label={label} description={t('appearance.theme.fontSize.description')}
    isOverridden={isOverridden(SettingKey.FONT_SIZE)}>
    <Select value={saved.value} ariaLabel={label} disabled={saved.state === 'saving'}
      options={[
        ...(scope === 'project' ? [{ value: 'inherit', label: t('appearance.theme.colorTheme.notSet') }] : []),
        ...SIZES.map(({ size, label: name }) => ({ value: String(size), label: t(name) })),
        ...(isCustom ? [{ value: saved.value, label: t('appearance.theme.fontSize.custom', { size: saved.value }) }] : []),
      ]} onChange={saved.change} className="rounded border border-border-default bg-surface-overlay px-3 py-2 text-sm" />
    <SettingSaveStatus state={saved.state} label={label} onRetry={saved.flush} />
  </SettingRow>;
}
