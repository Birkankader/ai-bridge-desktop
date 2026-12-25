import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { ModelIdField } from './ModelIdField';
import { perProfile, useShownProfile } from './useShownProfile';
import { useProviderSave } from './useProviderSave';

/** The profile's own model, for the chats that have none of theirs, with an explicit listing from its endpoint. */
export const NativeModelRow = perProfile(function NativeModelRow() {
  const { t } = useTranslation('settings');
  const { data } = useShownProfile();
  const save = useProviderSave();
  return <SettingRow stacked label={t('native.model')} description={t('native.modelDescription')}>
    <div className="w-full">
      <ModelIdField chat label={t('native.model')} value={data?.model ?? ''}
        onSave={model => { void save.save({ model }); }} />
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.model')} onRetry={save.retry} />
    </div>
  </SettingRow>;
});
