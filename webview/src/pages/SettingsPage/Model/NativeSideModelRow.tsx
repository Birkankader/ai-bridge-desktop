import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { ModelIdField } from './ModelIdField';
import { useNativeProvider } from './useNativeProvider';
import { useProviderSave } from './useProviderSave';

/** An optional cheaper model for titles and commit messages. An empty box clears it. */
export function NativeSideModelRow() {
  const { t } = useTranslation('settings');
  const { data } = useNativeProvider();
  const save = useProviderSave();
  return <SettingRow stacked label={t('native.sideModel')} description={t('native.sideModelDescription')}>
    <div className="w-full">
      <ModelIdField label={t('native.sideModel')} value={data?.sideModel ?? ''}
        onSave={model => { void save.save({ sideModel: model.trim() === '' ? null : model.trim() }); }} />
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.sideModel')} onRetry={save.retry} />
    </div>
  </SettingRow>;
}
