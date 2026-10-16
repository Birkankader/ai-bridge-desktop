import { useTranslation } from '@/i18n';
import { SettingSection } from '../common';

export function ReleasesSettings() {
  const { t } = useTranslation('aibridge');
  return <div className="max-w-2xl">
    <h2 className="mb-6 text-xl font-semibold text-text-primary">{t('independence.updatesTitle')}</h2>
    <SettingSection title={t('independence.installTitle')}>
      <p className="py-4 text-sm leading-relaxed text-text-secondary">{t('independence.installInstructions')}</p>
      <p className="pb-4 text-sm leading-relaxed text-text-secondary">{t('independence.manualUpdates')}</p>
    </SettingSection>
  </div>;
}
