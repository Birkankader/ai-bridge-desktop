import { useEffect, useState, type KeyboardEvent } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType, type SessionParent } from '@/shared';

interface WaitingMessage {
  messageId: string;
  content: string;
}

interface SteersPush {
  sessionId?: string;
  waiting?: WaitingMessage[];
  returned?: WaitingMessage[];
}

interface Props {
  parent: SessionParent;
  workingDir: string | null;
  /** The task is running or waiting on an answer; otherwise only a message that came back is shown. */
  active: boolean;
}

const buttonClass = 'rounded-md border border-border-default px-2 py-1 text-[0.923rem] text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus disabled:cursor-default disabled:opacity-50';

const after = (existing: string, added: string) => (existing ? `${existing}\n\n${added}` : added);

/**
 * The message box of a running built-in child. What is written waits for the task's current step and
 * is read before its next model request; it never interrupts a tool or ends the task. A message the
 * task ended without reading comes back into the box.
 */
export function ChildChatSteerBox({ parent, workingDir, active }: Props) {
  const { t } = useTranslation('chat');
  const { send } = useBridge();
  const { subscribe } = useBridgeContext();
  const [text, setText] = useState('');
  const [waiting, setWaiting] = useState<WaitingMessage[]>([]);
  const [returned, setReturned] = useState(false);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState('');
  const { childSessionId } = parent;

  useEffect(() => subscribe(MessageType.NATIVE_TASK_STEERS, (message) => {
    const push = (message.payload ?? {}) as SteersPush;
    if (push.sessionId !== childSessionId) return;
    setWaiting(push.waiting ?? []);
    const back = (push.returned ?? []).map(item => item.content);
    if (back.length > 0) {
      setText(current => after(current, back.join('\n\n')));
      setReturned(true);
    }
  }), [childSessionId, subscribe]);

  const scope = {
    workingDir, rootSessionId: parent.rootSessionId, rootRunId: parent.rootRunId, taskId: parent.taskId, childSessionId,
  };
  const failed = (caught: unknown) => setError(caught instanceof Error ? caught.message : String(caught));

  const submit = () => {
    if (!active || !text.trim() || sending) return;
    setError('');
    setReturned(false);
    setSending(true);
    send<{ waiting?: WaitingMessage[] }>(MessageType.STEER_NATIVE_TASK, { ...scope, content: text })
      .then((ack) => {
        setText('');
        setWaiting(ack?.waiting ?? []);
      })
      .catch(failed)
      .finally(() => setSending(false));
  };
  const withdraw = (item: WaitingMessage) => {
    setError('');
    send<{ waiting?: WaitingMessage[] }>(MessageType.CANCEL_NATIVE_TASK_STEER, { ...scope, messageId: item.messageId })
      .then((ack) => {
        setWaiting(ack?.waiting ?? []);
        setText(current => after(current, item.content));
      })
      .catch(failed);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing && event.keyCode !== 229) {
      event.preventDefault();
      submit();
    }
  };

  const placeholder = t('childChat.steerPlaceholder');
  // Once the task is over only a message that came back is worth showing, so it is not lost.
  if (!active && !returned) return null;
  return (
    <div className="flex w-full flex-col gap-1">
      {returned && <p role="status" className="m-0 text-[0.923rem] text-state-warning-fg">{t('childChat.steerReturned')}</p>}
      <div className="flex items-end gap-2">
        <textarea
          aria-label={placeholder}
          aria-describedby={active ? 'child-chat-steer-hint' : undefined}
          readOnly={!active}
          dir="auto"
          rows={Math.min(6, Math.max(2, text.split('\n').length))}
          value={text}
          placeholder={placeholder}
          onChange={event => setText(event.target.value)}
          onKeyDown={onKeyDown}
          className="min-w-0 flex-1 resize-none rounded-md border border-border-default bg-surface-base px-2 py-1 text-start text-[0.9615rem] text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
        />
        <button type="button" className={buttonClass} disabled={!active || !text.trim() || sending} onClick={submit}>
          {t('childChat.steerSend')}
        </button>
      </div>
      {/* Once the task is over nothing will read a message, so the promise goes with it. */}
      {active && <p id="child-chat-steer-hint" className="m-0 text-[0.846rem] text-text-tertiary">{t('childChat.steerHint')}</p>}
      {waiting.length > 0 && <p className="m-0 text-[0.846rem] text-text-tertiary">{t('childChat.steerWaiting')}</p>}
      {waiting.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-1 p-0" aria-label={t('childChat.steerWaiting')}>
          {waiting.map(item => (
            <li key={item.messageId} className="flex items-start gap-2">
              <span className="min-w-0 flex-1 text-[0.923rem] text-text-secondary">
                <span dir="auto" title={item.content} className="line-clamp-2 whitespace-pre-wrap break-words">{item.content}</span>
              </span>
              <button type="button" className={buttonClass} onClick={() => withdraw(item)}>{t('childChat.steerWithdraw')}</button>
            </li>
          ))}
        </ul>
      )}
      {error && <p role="alert" className="m-0 text-[0.923rem] text-state-error-fg">{error}</p>}
    </div>
  );
}
