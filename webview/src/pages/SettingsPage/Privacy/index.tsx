import { SettingSection } from '../common';
import { useTranslation } from '@/i18n';

export function PrivacySettings() {
  const { t } = useTranslation('aibridge');
  return <div className="max-w-2xl">
    <h2 className="mb-6 text-xl font-semibold text-text-primary">{t('independence.privacyTitle')}</h2>
    <SettingSection title={t('independence.localDataTitle')}>
      <p className="py-4 text-sm leading-relaxed text-text-secondary">{t('independence.localData')}</p>
    </SettingSection>
    <SettingSection title={t('independence.networkTitle')}>
      <p className="py-4 text-sm leading-relaxed text-text-secondary">{t('independence.network')}</p>
      <p className="pb-4 text-sm leading-relaxed text-text-secondary">{t('independence.noTelemetry')}</p>
    </SettingSection>
  </div>;
}
