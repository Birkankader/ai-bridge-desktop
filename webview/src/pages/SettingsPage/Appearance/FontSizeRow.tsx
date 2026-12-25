import { Select } from '@/components/Select';
import { useSettings } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useIsOverriddenByProject } from '@/utils/settingsScope';
import { SettingRow } from '../common';
import { useSavedSetting } from '../common/useSavedSetting';
import { SettingSaveStatus } from '../common/SettingSaveStatus';
import { useInheritLabel } from '../common/useInheritLabel';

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
  const inheritLabel = useInheritLabel();
  const { settings, scopeSettings, scope, updateSettingWithScope, resetToGlobal } = useSettings();
  const isOverridden = useIsOverriddenByProject();
  const label = t('appearance.theme.fontSize.label');
  const stored = scopeSettings[SettingKey.FONT_SIZE];
  const value = stored !== undefined ? String(stored) : scope === 'project' ? 'inherit' : String(DEFAULT_SETTINGS[SettingKey.FONT_SIZE]);
  const saved = useSavedSetting(value, async next => {
    if (next === 'inherit') await resetToGlobal(SettingKey.FONT_SIZE, { throwOnError: true });
    else await updateSettingWithScope(SettingKey.FONT_SIZE, Number(next), scope, { throwOnError: true });
  }, label);
  // A size written by hand or by an older version is shown as it is, not rounded to a choice.
  const nameOf = (size: string) => {
    const known = SIZES.find((choice) => String(choice.size) === size);
    return known ? t(known.label) : t('appearance.theme.fontSize.custom', { size });
  };
  const isCustom = saved.value !== 'inherit' && !SIZES.some(({ size }) => String(size) === saved.value);
  const inEffect = String(settings[SettingKey.FONT_SIZE] ?? DEFAULT_SETTINGS[SettingKey.FONT_SIZE]);
  return <SettingRow label={label} description={t('appearance.theme.fontSize.description')}
    isOverridden={isOverridden(SettingKey.FONT_SIZE)}>
    <Select value={saved.value} ariaLabel={label} disabled={saved.state === 'saving'}
      options={[
        ...(scope === 'project' ? [{ value: 'inherit', label: inheritLabel(value === 'inherit', nameOf(inEffect)) }] : []),
        ...SIZES.map(({ size }) => ({ value: String(size), label: nameOf(String(size)) })),
        ...(isCustom ? [{ value: saved.value, label: nameOf(saved.value) }] : []),
      ]} onChange={saved.change} />
    <SettingSaveStatus state={saved.state} label={label} onRetry={saved.flush} />
  </SettingRow>;
}
