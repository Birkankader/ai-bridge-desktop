import { useTranslation } from '@/i18n';
import { SettingRow } from '../common';
import { useNativeProvider } from './useNativeProvider';

export function NativeImageInputRow() {
  const { t } = useTranslation('settings');
  const { data, update } = useNativeProvider();
  return <SettingRow label={t('native.imageInput')} description={t('native.imageInputDescription')}>
    <input aria-label={t('native.imageInput')} type="checkbox" checked={data?.imageInput === true}
      onChange={event => { void update({ imageInput: event.target.checked }); }} />
  </SettingRow>;
}
