import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { ModelIdField } from './ModelIdField';
import { perProfile, useShownProfile } from './useShownProfile';
import { useProviderSave } from './useProviderSave';

/** An optional cheaper model for titles and commit messages. An empty box clears it. */
export const NativeSideModelRow = perProfile(function NativeSideModelRow() {
  const { t } = useTranslation('settings');
  const { data } = useShownProfile();
  const save = useProviderSave();
  return <SettingRow stacked label={t('native.sideModel')} description={t('native.sideModelDescription')}>
    <div className="w-full">
      <ModelIdField chat label={t('native.sideModel')} value={data?.sideModel ?? ''}
        onSave={model => { void save.save({ sideModel: model.trim() === '' ? null : model.trim() }); }} />
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.sideModel')} onRetry={save.retry} />
    </div>
  </SettingRow>;
});
