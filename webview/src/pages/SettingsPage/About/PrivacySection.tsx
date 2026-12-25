import { Detail, DetailList, ItemFold, SettingSection } from '../common';
import { useTranslation } from '@/i18n';

/** Who gets what, in the order a reader asks: what is kept here, the model, then everything else. */
const FACTS = [
  'here', 'provider', 'webSearch', 'mcp', 'atlassian', 'reviews', 'microphone', 'voiceControl', 'speechModel',
  'plugins', 'office', 'bugReport', 'updates',
] as const;

/**
 * What stays on this device and what goes to whom. The promise is in sight; the list behind it is long
 * and read once, so it waits closed. This is the one panel of Settings that folds (see its CLAUDE.md).
 */
export function PrivacySection() {
  const { t } = useTranslation('aibridge');
  return (
    <SettingSection title={t('independence.privacyTitle')} description={t('independence.noTelemetry')}>
      <div className="py-2">
        <ItemFold summary={<span className="text-sm font-medium text-text-primary">{t('independence.dataTitle')}</span>}>
          <DetailList>
            {FACTS.map((fact) => (
              <Detail key={fact} label={t(`independence.data.${fact}.label`)}>{t(`independence.data.${fact}.text`)}</Detail>
            ))}
          </DetailList>
        </ItemFold>
      </div>
    </SettingSection>
  );
}
