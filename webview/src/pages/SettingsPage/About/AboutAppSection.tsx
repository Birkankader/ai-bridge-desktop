import { SettingSection, SettingRow } from '../common';
import { useTranslation } from '@/i18n';
import { APP_NAME, APP_OWNER } from '@/config/app';

/** Who makes AI Bridge, how to install it, and its license. */
export function AboutAppSection() {
  const { t } = useTranslation('aibridge');

  return (
    <>
      <SettingSection title={APP_NAME}>
        <SettingRow label={t('independence.owner')}>
          <span className="text-sm text-text-secondary">{APP_OWNER}</span>
        </SettingRow>
        <p className="pb-4 text-sm leading-relaxed text-text-secondary">{t('independence.description')}</p>
      </SettingSection>
      <SettingSection title={t('independence.helpTitle')}>
        <p className="py-4 text-sm leading-relaxed text-text-secondary">{t('independence.help')}</p>
        <p className="pb-4 text-sm leading-relaxed text-text-secondary">{t('independence.installInstructions')}</p>
      </SettingSection>
      <SettingSection title={t('independence.creditsTitle')}>
        <p className="py-4 text-sm leading-relaxed text-text-secondary">{t('independence.credits')}</p>
        <p className="pb-4 text-sm leading-relaxed text-text-secondary">{t('independence.providerCredit')}</p>
      </SettingSection>
    </>
  );
}
