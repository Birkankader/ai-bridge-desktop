import { SettingSection, SettingRow } from '../common';
import { OpenPageButton } from '../Behaviour/OpenPageButton';
import { useTranslation } from '@/i18n';
import { APP_NAME, APP_OWNER } from '@/config/app';
import { openGuide } from '@/utils/openGuide';

/** What AI Bridge is, who makes it, the way to its Guide, and its license. */
export function AboutAppSection() {
  const { t } = useTranslation('aibridge');

  return (
    <>
      <SettingSection title={APP_NAME} description={t('independence.description')}>
        <SettingRow label={t('independence.helpTitle')} description={t('independence.help')}>
          <OpenPageButton label={t('shell:palette.guide')} onClick={openGuide} />
        </SettingRow>
        <SettingRow label={t('independence.owner')}>
          <span className="text-sm text-text-secondary">{APP_OWNER}</span>
        </SettingRow>
      </SettingSection>
      <SettingSection title={t('independence.creditsTitle')}>
        <p className="py-4 text-sm leading-relaxed text-text-secondary">{t('independence.credits')}</p>
        <p className="pb-4 text-sm leading-relaxed text-text-secondary">{t('independence.providerCredit')}</p>
      </SettingSection>
    </>
  );
}
