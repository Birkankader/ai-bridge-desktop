import { useSettings } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';
import { SettingKey } from '@/types/settings';
import { Select } from '@/components/Select';
import { useIsOverriddenByProject } from '@/utils/settingsScope';
import { SettingRow } from '../common';
import { useSavedSetting } from '../common/useSavedSetting';
import { SettingSaveStatus } from '../common/SettingSaveStatus';
import { useInheritLabel } from '../common/useInheritLabel';

export function DensityRow() {
  const { scope } = useSettings();
  return <DensityControl key={scope} />;
}

function DensityControl() {
  const { t } = useTranslation('settings');
  const inheritLabel = useInheritLabel();
  const { settings, scopeSettings, scope, updateSettingWithScope, resetToGlobal } = useSettings();
  const isOverridden = useIsOverriddenByProject();
  const value = scopeSettings[SettingKey.UI_DENSITY] ?? (scope === 'project' ? 'inherit' : 'compact');
  const saved = useSavedSetting(value, async next => {
    if (next === 'inherit') await resetToGlobal(SettingKey.UI_DENSITY, { throwOnError: true });
    else await updateSettingWithScope(SettingKey.UI_DENSITY, next as 'compact' | 'comfortable', scope, { throwOnError: true });
  }, t('density.label'));
  return <SettingRow label={t('density.label')} description={t('density.description')}
    isOverridden={isOverridden(SettingKey.UI_DENSITY)}>
    <Select value={saved.value} ariaLabel={t('density.label')} disabled={saved.state === 'saving'}
      options={[
        ...(scope === 'project' ? [{ value: 'inherit', label: inheritLabel(value === 'inherit', t(`density.${settings[SettingKey.UI_DENSITY] ?? 'compact'}`)) }] : []),
        { value: 'compact', label: t('density.compact') }, { value: 'comfortable', label: t('density.comfortable') },
      ]} onChange={saved.change} />
    <SettingSaveStatus state={saved.state} label={t('density.label')} onRetry={saved.flush} />
  </SettingRow>;
}
