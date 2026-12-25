import { WorkbenchMark } from '@/components/WorkbenchMark';
import { APP_NAME } from '@/config/app';
import { useEffect, useState } from 'react';
import { ExclamationTriangleIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { useSessionContext } from '@/contexts/SessionContext';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { INPUT_MODES, InputModeValues } from '@/types/chatInput';
import { GettingStarted } from '@/components/GettingStarted/GettingStarted';
import { insertIntoComposer } from './ChatInput/composerEvents';
import { useNativeProvider } from '@/pages/SettingsPage/Model/useNativeProvider';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { openGuide } from '@/utils/openGuide';
import { Route } from '@/router';
import { useCliConfig } from '@/contexts/CliConfigContext';
import { useEngineCapabilities } from '@/hooks/useEngineCapabilities';
import { agentName, useChatHarness } from '@/hooks/useChatHarness';
import { NativeSetupWizard, offersNativeSetup } from '@/components/NativeSetup/NativeSetupWizard';
import { WelcomeSpan } from './WelcomeSpan';
import { Button } from '@/components/Button';
import { useLedgerView } from '@/hooks/useLedgerView';
import { useChatNativeModelOrNull } from '@/contexts/ChatStreamContext';
import { LedgerWelcome } from './LedgerWelcome';

export const EmptyState = () => {
  const { t } = useTranslation('chat');
  const { workingDirectory, inputMode, sessions, availableModes, setInputMode } = useSessionContext();
  const { data: provider } = useNativeProvider();
  const ledger = useLedgerView();
  const chatModel = useChatNativeModelOrNull();
  const { controlResponse } = useCliConfig();
  // What this chat's agent can really do: the welcome text promises no more
  // than the composer offers (a disabled paperclip must not be advertised).
  const capabilities = useEngineCapabilities(controlResponse?.response.response.capabilities);
  const harness = useChatHarness();
  const agent = agentName(harness);
  const appSettings = useSettingsOrNull();
  const folderless = appSettings?.chatWithoutFolder;
  // Not before the settings have answered: until then the harness is only the default, and a
  // Claude Code user or someone who already skipped must not see this for a moment.
  const offered = appSettings !== null && !appSettings.isLoading && offersNativeSetup(
    provider, harness, appSettings.settings[SettingKey.NATIVE_SETUP_CLOSED] === true);
  // Open until the user closes it: its own save makes a connection, and Done is still ahead then.
  const [wizardOpen, setWizardOpen] = useState(false);
  useEffect(() => { if (offered) setWizardOpen(true); }, [offered]);
  const closeWizard = () => {
    setWizardOpen(false);
    // A save that fails says so in a toast; this window still moves on rather than trap the user.
    void appSettings?.updateSettingWithScope(SettingKey.NATIVE_SETUP_CLOSED, true, 'global');
  };
  const needsSetup = provider !== undefined
    && (!provider.hasApiKey || !provider.endpoint || !provider.model);
  // Closing the wizard once must not lose it: a chat on the built-in agent that still has no
  // connection opens it again from the setup button and the first getting-started step.
  const setUp = () => {
    if (harness === 'native') setWizardOpen(true);
    else void openSettingsAt(Route.SETTINGS_MODEL);
  };
  const mode = INPUT_MODES[inputMode];
  const danger = inputMode === InputModeValues.BYPASS || inputMode === InputModeValues.AUTO;
  // The first steps, ticked as they are done. Only once the settings have answered: until then
  // the window cannot tell a project from the folder of the chats without one.
  const gettingStarted = harness === 'native' && provider !== undefined && appSettings !== null && !appSettings.isLoading && (
    <GettingStarted
      connected={!needsSetup}
      inProject={!folderless && Boolean(workingDirectory)}
      hasChats={sessions.length > 0}
      inPlanMode={inputMode === InputModeValues.PLAN}
      onPlanMode={availableModes.includes(InputModeValues.PLAN) ? () => setInputMode(InputModeValues.PLAN) : undefined}
      onConnect={setUp}
    />
  );
  if (wizardOpen) {
    return (
      <div className="workbench-empty h-full flex flex-col items-center" data-welcome="setup">
        <div className="workbench-welcome-brand">
          <WorkbenchMark className="h-9 w-9" />
          <h1>{APP_NAME}</h1>
        </div>
        <NativeSetupWizard onClose={closeWizard} />
      </div>
    );
  }
  if (ledger) {
    return (
      <LedgerWelcome
        folder={folderless ? undefined : workingDirectory?.split(/[\\/]/).filter(Boolean).pop()}
        path={workingDirectory}
        model={harness === 'native' ? chatModel ?? provider?.model : undefined}
        modeLabel={t(`aibridge:modes.${inputMode}.label`, { defaultValue: mode.label })}
        needsSetup={needsSetup}
        onSetUp={setUp}
        gettingStarted={gettingStarted || undefined}
      />
    );
  }
  return (
    <div className="workbench-empty h-full flex flex-col items-center">
      <WelcomeSpan />
      <div className="workbench-welcome-brand">
        <WorkbenchMark className="h-9 w-9" />
        <h1>{APP_NAME}</h1>
      </div>
      <p className="workbench-welcome-hint">
        {folderless ? t('emptyState.chatHint') : capabilities.attachments ? t('emptyState.hint') : t('emptyState.hintNoAttachments')}
      </p>
      {/* Nothing works before the agent has a connection, so that is the one
          action this screen asks for. */}
      {needsSetup && (
        <Button variant="primary" size="lg" className="mt-4" onClick={setUp}>
          {t('emptyState.setupAgent')}
        </Button>
      )}
      {/* The way to everything this screen does not name: the guide, by the job to be done. */}
      <button type="button" onClick={openGuide}
        className="mt-2 mb-1 shrink-0 rounded-[8px] px-2.5 py-1 text-xs text-text-secondary underline decoration-border-default underline-offset-4 transition-colors hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus">
        {t('emptyState.guide')}
      </button>
      {!folderless && !appSettings?.projectError && (
        <>
          <div className="workbench-starters" aria-label={t('starters.label')}>
            {/* A starter only fills the composer: the title says so instead of a line of its own. */}
            {(['explain', 'review', 'plan'] as const).map(id => <button key={id} type="button" title={t('starters.editFirst')}
              onClick={() => insertIntoComposer(t(`starters.${id}.prompt`))}>
              {t(`starters.${id}.label`)}
            </button>)}
          </div>
          {/* A mode that runs commands without asking is a warning in the colours the composer's
              edge takes in that mode, not one more grey line. */}
          <p className={danger ? 'workbench-start-context workbench-start-danger' : 'workbench-start-context'}
            role={danger ? 'note' : undefined} title={workingDirectory ?? ''}>
            {danger && <ExclamationTriangleIcon aria-hidden="true" className="h-4 w-4 shrink-0" />}
            <span className="max-w-[45%] shrink-0 truncate">{workingDirectory?.split(/[\\/]/).filter(Boolean).pop()}</span>
            <span aria-hidden="true"> · </span>
            <span>{t(`aibridge:modes.${inputMode}.description`, { defaultValue: mode.description, agent })}</span>
          </p>
        </>
      )}
      {gettingStarted}
    </div>
  );
};
