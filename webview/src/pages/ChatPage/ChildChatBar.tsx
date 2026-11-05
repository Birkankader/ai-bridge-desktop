import { useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { useSessionContext } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { MessageType, type SessionParent } from '@/shared';
import { ChildChatSteerBox } from './ChildChatSteerBox';

interface Props {
  parent: SessionParent;
  /** The child is running or waiting on an answer. */
  active: boolean;
}

/**
 * What stands where the composer would be in a child chat: the parent chat directs its children, so
 * this one has the way back and a way to stop it, and a plain message box while the task runs. An
 * approval it asks for is answered on the card above, like in any chat.
 */
export function ChildChatBar({ parent, active }: Props) {
  const { t } = useTranslation('chat');
  const { send } = useBridge();
  const { navigateToSession, workingDirectory } = useSessionContext();
  const [error, setError] = useState('');
  const stop = () => {
    setError('');
    void Promise.resolve(send(MessageType.CANCEL_NATIVE_TASK, {
      workingDir: workingDirectory, rootSessionId: parent.rootSessionId, rootRunId: parent.rootRunId, taskId: parent.taskId,
    })).catch((caught: unknown) => setError(caught instanceof Error ? caught.message : String(caught)));
  };
  const buttonClass = 'rounded-md border border-border-default px-2 py-1 text-[0.923rem] text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';
  return (
    <div data-child-chat-bar className="mx-auto w-full max-w-column px-4 pb-3 pt-1">
      <div className="flex flex-wrap items-center gap-2 rounded-lg border border-border-default bg-surface-raised px-3 py-2">
        <p className="m-0 min-w-0 flex-1 text-[0.9615rem] text-text-secondary">{t('childChat.notice')}</p>
        {active && <button type="button" className={buttonClass} onClick={stop}>{t('childChat.stop')}</button>}
        <button type="button" className={buttonClass} onClick={() => navigateToSession(parent.rootSessionId, workingDirectory ?? undefined)}>
          {t('childChat.backToParent')}
        </button>
        {error && <p role="alert" className="m-0 w-full text-[0.923rem] text-state-error-fg">{error}</p>}
        {/* A running built-in child reads what is written here at its next step. */}
        {!parent.readOnly && <ChildChatSteerBox key={parent.childSessionId} parent={parent} workingDir={workingDirectory} active={active} />}
        {!active && <p className="m-0 w-full text-[0.923rem] text-text-tertiary">{t('childChat.followUpHint')}</p>}
      </div>
    </div>
  );
}
