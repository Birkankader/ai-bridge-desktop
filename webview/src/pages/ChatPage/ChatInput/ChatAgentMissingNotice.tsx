import { useSessionContext } from '@/contexts/SessionContext';
import { useChatHarness } from '@/hooks/useChatHarness';
import { useHarnessStatuses } from '@/hooks/useHarnessStatuses';
import { useTranslation } from '@/i18n';
import { Route } from '@/router/routes';
import { HARNESS_LABELS, type HarnessId } from '@/shared';
import { Button } from '@/components/Button';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { InputBanner } from '../InputBanner';

/**
 * Says so when the chat on screen runs on an optional agent this computer does not have, so a
 * send that cannot start is explained before it is tried. Only this window's own answer counts:
 * never the remembered one and never while a check runs. The composer stays usable.
 */
export function ChatAgentMissingNotice() {
  const agent = useChatHarness();
  // The built-in agent is always there, and a chat on it asks nothing.
  return agent === 'native' ? null : <MissingAgent agent={agent} />;
}

function MissingAgent({ agent }: { agent: HarnessId }) {
  const { t } = useTranslation('chat');
  const { resetToNewSession } = useSessionContext();
  const { statuses, checking } = useHarnessStatuses();
  const missing = !checking && statuses?.some((status) => status.harness === agent && status.installed === false) === true;
  if (!missing) return null;

  const name = HARNESS_LABELS[agent];
  return (
    <InputBanner
      message={t('chatInput.agentMissing.message', { agent: name })}
      actions={(
        <>
          <Button variant="line" size="sm" onClick={() => void openSettingsAt(Route.SETTINGS_MODEL, { agent })}>
            {t('chatInput.agentMissing.setup')}
          </Button>
          <Button variant="quiet" size="sm" onClick={resetToNewSession}>
            {t('chatInput.agentMissing.newChat')}
          </Button>
        </>
      )}
    />
  );
}
