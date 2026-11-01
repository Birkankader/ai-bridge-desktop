import { WorkbenchMark } from '@/components/WorkbenchMark';
import { APP_NAME } from '@/config/app';
import { useTranslation } from '@/i18n';
import { useSessionContext } from '@/contexts/SessionContext';
import { INPUT_MODES } from '@/types/chatInput';
import { insertIntoComposer } from './ChatInput/composerEvents';
import { useNativeProvider } from '@/pages/SettingsPage/Model/useNativeProvider';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { Route } from '@/router';
import { useCliConfig } from '@/contexts/CliConfigContext';
import { useEngineCapabilities } from '@/hooks/useEngineCapabilities';
import { agentName, useChatHarness } from '@/hooks/useChatHarness';

export const EmptyState = () => {
  const { t } = useTranslation('chat');
  const { workingDirectory, inputMode } = useSessionContext();
  const { data: provider } = useNativeProvider();
  const { controlResponse } = useCliConfig();
  // What this chat's agent can really do: the welcome text promises no more
  // than the composer offers (a disabled paperclip must not be advertised).
  const capabilities = useEngineCapabilities(controlResponse?.response.response.capabilities);
  const agent = agentName(useChatHarness());
  const needsSetup = provider !== undefined
    && (!provider.hasApiKey || !provider.endpoint || !provider.model);
  const mode = INPUT_MODES[inputMode];
  return (
    <div className="workbench-empty h-full flex flex-col items-center justify-center">
      <div className="workbench-welcome-brand">
        <WorkbenchMark className="h-12 w-12" />
        <h1>{APP_NAME}</h1>
      </div>
      <p className="workbench-welcome-hint">
        {capabilities.attachments ? t('emptyState.hint') : t('emptyState.hintNoAttachments')}
      </p>
      <p className="text-xs text-text-secondary mt-1">{t('emptyState.builtIn', { agent })}</p>
      {/* Nothing works before the agent has a connection, so that is the one
          action this screen asks for. */}
      {needsSetup && (
        <button type="button" onClick={() => { void openSettingsAt(Route.SETTINGS_MODEL); }}
          className="mt-4 rounded-lg bg-accent-primary px-5 py-2.5 text-sm font-semibold text-text-inverse shadow-token-md transition-opacity hover:opacity-90 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus">
          {t('emptyState.setupAgent')}
        </button>
      )}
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
        <span>{t(`aibridge:modes.${inputMode}.description`, { defaultValue: mode.description, agent })}</span>
      </p>
    </div>
  );
};
