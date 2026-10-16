import { SettingSection } from '../common';
import { useTranslation } from '@/i18n';

export function VoiceSection() {
  const { t } = useTranslation('aibridge');
  return <SettingSection title={t('independence.voiceTitle')}>
    <p className="py-4 text-sm leading-relaxed text-text-secondary">{t('independence.voiceUnavailable')}</p>
  </SettingSection>;
}
