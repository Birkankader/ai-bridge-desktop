import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { ModelIdField } from './ModelIdField';
import { useNativeProvider } from './useNativeProvider';
import { useProviderSave } from './useProviderSave';

/** The active profile's exact model ID, with an explicit listing from the provider's own endpoint. */
export function NativeModelRow() {
  const { t } = useTranslation('settings');
  const { data } = useNativeProvider();
  const save = useProviderSave();
  return <SettingRow stacked label={t('native.model')} description={t('native.modelDescription')}>
    <div className="w-full">
      <ModelIdField label={t('native.model')} value={data?.model ?? ''}
        onSave={model => { void save.save({ model }); }} />
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.model')} onRetry={save.retry} />
    </div>
  </SettingRow>;
}
