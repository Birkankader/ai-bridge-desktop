import { useTranslation } from '@/i18n';
import { UsageReportSection } from '@/components/AccountUsageModal/UsageReportSection';
import { CcbNotInstalledNotice } from './CcbNotInstalledNotice';

export function UsageSettings() {
  const { t } = useTranslation('aibridge');
  return <div>
    <h2 className="mb-6 text-xl font-semibold text-text-primary">{t('independence.providerUsage')}</h2>
    <CcbNotInstalledNotice />
    <UsageReportSection />
  </div>;
}
