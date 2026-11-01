import { useState } from 'react';
import { useSessionContext } from '@/contexts/SessionContext';
import { useSettings } from '@/contexts/SettingsContext';
import { useChatHarness } from '@/hooks/useChatHarness';
import { useTranslation } from '@/i18n';
import { HARNESS_LABELS, isHarnessId } from '@/shared';
import { InputBanner } from '../InputBanner';

/** Chats whose notice was closed. Until the window reloads: a reminder should not nag, nor be lost for good. */
const dismissed = new Set<string>();

/**
 * Says so when the chat on screen runs on another agent than a new chat would start on.
 * A chat keeps the agent it started on, so its placeholder and models are that agent's
 * whatever Settings names as the default; without this line that reads as the setting
 * not working.
 */
export function ChatAgentNotice() {
  const { t } = useTranslation('chat');
  const agent = useChatHarness();
  const { settings } = useSettings();
  const { currentSessionId, resetToNewSession } = useSessionContext();
  const [, setClosed] = useState(0);
  const next = settings.harness;

  if (!currentSessionId || !isHarnessId(next) || next === agent || dismissed.has(currentSessionId)) return null;
  return (
    <InputBanner
      message={t('chatInput.agentNotice.message', { agent: HARNESS_LABELS[agent], next: HARNESS_LABELS[next] })}
      actions={(
        <button
          type="button"
          onClick={resetToNewSession}
          className="rounded-md px-2 py-0.5 font-medium text-text-link hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
        >
          {t('chatInput.agentNotice.newChat', { next: HARNESS_LABELS[next] })}
        </button>
      )}
      onClose={() => {
        dismissed.add(currentSessionId);
        setClosed((count) => count + 1);
      }}
    />
  );
}
