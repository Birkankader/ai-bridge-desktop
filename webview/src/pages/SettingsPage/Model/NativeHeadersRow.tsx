import { useTranslation } from '@/i18n';
import { SettingRow } from '../common';
import { JsonObjectField } from './JsonObjectField';
import { perProfile } from './useShownProfile';

export const NativeHeadersRow = perProfile(function NativeHeadersRow() {
  const { t } = useTranslation('settings');
  return <SettingRow stacked label={t('native.headers')} description={t('native.headersDescription')}>
    <JsonObjectField field="headers" label={t('native.headers')} placeholder={'{ "x-team": "core" }'} />
  </SettingRow>;
});
