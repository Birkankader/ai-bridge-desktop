import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { SettingRow, SettingSaveStatus } from '../common';
import { perProfile, useShownProfile } from './useShownProfile';
import { useProviderSave } from './useProviderSave';

export const NativeImageInputRow = perProfile(function NativeImageInputRow() {
  const { t } = useTranslation('settings');
  const { data } = useShownProfile();
  const save = useProviderSave();
  return <SettingRow label={t('native.imageInput')} description={t('native.imageInputDescription')}>
    <div>
      <ToggleSwitch
        checked={data?.imageInput === true}
        ariaLabel={t('native.imageInput')}
        disabled={save.state === 'saving'}
        onChange={(checked) => { void save.save({ imageInput: checked }); }}
      />
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.imageInput')} onRetry={save.retry} />
    </div>
  </SettingRow>;
});
