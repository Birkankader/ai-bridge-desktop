import { SettingSection } from '../common';
import { useTranslation } from '@/i18n';

/** What stays on this device and what goes to the provider the user configured. */
export function PrivacySection() {
  const { t } = useTranslation('aibridge');
  return (
    <SettingSection title={t('independence.privacyTitle')}>
      <h3 className="pt-4 text-sm font-medium text-text-primary">{t('independence.localDataTitle')}</h3>
      <p className="py-2 text-sm leading-relaxed text-text-secondary">{t('independence.localData')}</p>
      <h3 className="pt-2 text-sm font-medium text-text-primary">{t('independence.networkTitle')}</h3>
      <p className="py-2 text-sm leading-relaxed text-text-secondary">{t('independence.network')}</p>
      <p className="py-2 text-sm leading-relaxed text-text-secondary">{t('independence.noTelemetry')}</p>
      <p className="pb-4 text-sm leading-relaxed text-text-secondary">{t('independence.updateCheck')}</p>
    </SettingSection>
  );
}
