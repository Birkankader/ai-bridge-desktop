import { useSettings } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';
import { SettingKey } from '@/types/settings';
import { Select } from '@/components/Select';
import { useIsOverriddenByProject } from '@/utils/settingsScope';
import { SettingRow } from '../common';
import { useSavedSetting } from '../common/useSavedSetting';
import { SettingSaveStatus } from '../common/SettingSaveStatus';

export function DensityRow() {
  const { scope } = useSettings();
  return <DensityControl key={scope} />;
}

function DensityControl() {
  const { t } = useTranslation('settings');
  const { scopeSettings, scope, updateSettingWithScope, resetToGlobal } = useSettings();
  const isOverridden = useIsOverriddenByProject();
  const value = scopeSettings[SettingKey.UI_DENSITY] ?? (scope === 'project' ? 'inherit' : 'compact');
  const saved = useSavedSetting(value, async next => {
    if (next === 'inherit') await resetToGlobal(SettingKey.UI_DENSITY, { throwOnError: true });
    else await updateSettingWithScope(SettingKey.UI_DENSITY, next as 'compact' | 'comfortable', scope, { throwOnError: true });
  }, t('density.label'));
  return <SettingRow settingId="density" label={t('density.label')} description={t('density.description')}
    isOverridden={isOverridden(SettingKey.UI_DENSITY)}>
    <Select value={saved.value} ariaLabel={t('density.label')} disabled={saved.state === 'saving'}
      options={[
        ...(scope === 'project' ? [{ value: 'inherit', label: t('appearance.theme.colorTheme.notSet') }] : []),
        { value: 'compact', label: t('density.compact') }, { value: 'comfortable', label: t('density.comfortable') },
      ]} onChange={saved.change} className="rounded border border-border-default bg-surface-overlay px-3 py-2 text-sm" />
    <SettingSaveStatus state={saved.state} label={t('density.label')} onRetry={saved.flush} />
  </SettingRow>;
}
