import { useTranslation } from '@/i18n';
import { SettingRow } from '../common';
import { JsonObjectField } from './JsonObjectField';
import { perProfile } from './useShownProfile';

export const NativeExtraBodyRow = perProfile(function NativeExtraBodyRow() {
  const { t } = useTranslation('settings');
  return <SettingRow stacked label={t('native.extraBody')} description={t('native.extraBodyDescription')}>
    <JsonObjectField field="extraBody" label={t('native.extraBody')} placeholder={'{ "tool_stream": true }'} />
  </SettingRow>;
});
