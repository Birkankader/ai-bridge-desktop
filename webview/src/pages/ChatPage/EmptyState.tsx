import { WorkbenchMark } from '@/components/WorkbenchMark';
import { APP_NAME } from '@/config/app';
import { useTranslation } from '@/i18n';
import { useSessionContext } from '@/contexts/SessionContext';
import { INPUT_MODES } from '@/types/chatInput';
import { insertIntoComposer } from './ChatInput/composerEvents';

export const EmptyState = () => {
  const { t } = useTranslation('chat');
  const { workingDirectory, inputMode } = useSessionContext();
  const mode = INPUT_MODES[inputMode];
  return (
    <div className="workbench-empty h-full flex flex-col items-center justify-center">
      <div className="workbench-welcome-brand">
        <WorkbenchMark />
        <h1>{APP_NAME}</h1>
      </div>
      <p className="workbench-welcome-hint">{t('suggestedCommands.welcome')}</p>
      <p className="workbench-selection-hint">{t('codeSelection.hint')}</p>
      <div className="workbench-starters" aria-label={t('starters.label')}>
        {(['explain', 'review', 'plan'] as const).map(id => <button key={id} type="button"
          onClick={() => insertIntoComposer(t(`starters.${id}.prompt`))}>
          {t(`starters.${id}.label`)}
        </button>)}
      </div>
      <p className="text-xs text-text-secondary mt-2">{t('starters.editFirst')}</p>
      <p className="workbench-start-context" title={workingDirectory ?? ''}>
        <span>{workingDirectory?.split(/[\\/]/).filter(Boolean).pop()}</span>
        <span aria-hidden="true"> · </span>
        <span>{t(`aibridge:modes.${inputMode}.description`, { defaultValue: mode.description })}</span>
      </p>
    </div>
  );
};
