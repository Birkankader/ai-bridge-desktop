import { WorkbenchMark } from '@/components/WorkbenchMark';
import { APP_NAME } from '@/config/app';
import { useTranslation } from '@/i18n';

export const EmptyState = () => {
  const { t } = useTranslation('chat');
  return (
    <div className="workbench-empty h-full flex flex-col items-center justify-center">
      <div className="workbench-welcome-brand">
        <WorkbenchMark />
        <h1>{APP_NAME}</h1>
      </div>
      <p className="workbench-welcome-hint">{t('suggestedCommands.welcome')}</p>
      <p className="workbench-selection-hint">{t('codeSelection.hint')}</p>
    </div>
  );
};
