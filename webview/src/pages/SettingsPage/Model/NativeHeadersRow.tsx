import { useTranslation } from '@/i18n';
import { SettingRow } from '../common';
import { JsonObjectField } from './JsonObjectField';

export function NativeHeadersRow() {
  const { t } = useTranslation('settings');
  return <SettingRow stacked label={t('native.headers')} description={t('native.headersDescription')}>
    <JsonObjectField field="headers" label={t('native.headers')} placeholder={'{ "x-team": "core" }'} />
  </SettingRow>;
}
