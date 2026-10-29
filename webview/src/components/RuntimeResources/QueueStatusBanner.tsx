import { useRef, useState } from 'react';
import { ArrowsPointingInIcon, Bars2Icon, BoltIcon, CheckIcon, ChevronDownIcon, ChevronUpIcon, EllipsisHorizontalIcon, QueueListIcon, XMarkIcon } from '@heroicons/react/20/solid';
import { useChatStreamContext, useChatStreamMessages } from '@/contexts/ChatStreamContext';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, type RuntimeTask } from '@/shared';
import { useRuntimeLabels } from './labels';
import { getTextContent } from '@/types';
import { parseUserContent } from '@/pages/ChatPage/message-renderers/utils/parseUserContent';
import './queue.css';

export function QueueStatusBanner() {
  const { runtimeTask, pendingTasks, queuedMessages, apiRecoveryStatus, runtimeTaskError, reloadRuntimeTasks } = useChatStreamContext();
  const messages = useChatStreamMessages();
  const { send, isConnected } = useBridgeContext();
  const labels = useRuntimeLabels();
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const [collapsed, setCollapsed] = useState(false);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [openRow, setOpenRow] = useState<string | null>(null);
  const drag = useRef<{ id: string; startY: number; target: string | null } | null>(null);
  const [dropId, setDropId] = useState<string | null>(null);
  const tasks = (pendingTasks.length ? pendingTasks : runtimeTask && ['queued', 'starting'].includes(runtimeTask.state) ? [runtimeTask] : []).filter(task => !task.native?.nativeTaskId);
  const editable = tasks.filter(task => task.state === 'queued' && !task.steering && task.userMessageId);
  const selected = editable.filter(task => selectedIds.includes(task.id));
  const disabled = busy || isConnected === false;
  const recovering = apiRecoveryStatus && !['idle', 'failed'].includes(apiRecoveryStatus.phase);
  const preview = (task: RuntimeTask) => {
    const queued = queuedMessages.find(message => message.userMessageId === task.userMessageId && message.sessionId === task.sessionId);
    const row = messages.find(message => message.uuid === task.userMessageId);
    return parseUserContent(queued?.content ?? (row ? getTextContent(row) : '')).text || labels.queuedAttachment;
  };
  const perform = async (type: MessageType, payload: Record<string, unknown>) => {
    if (busyRef.current || isConnected === false) return;
    busyRef.current = true;
    setBusy(true);
    setFailure(null);
    try {
      await send(type, payload);
      if (type === MessageType.MERGE_QUEUED_TASKS) setSelectedIds([]);
    } catch (reason) {
      setFailure(reason instanceof Error ? reason.message : String(reason));
    } finally { busyRef.current = false; setBusy(false); }
  };
  const move = (fromId: string, toId: string) => {
    const ids = editable.map(task => task.id);
    const from = ids.indexOf(fromId), to = ids.indexOf(toId);
    if (from < 0 || to < 0 || from === to) return;
    ids.splice(to, 0, ids.splice(from, 1)[0]);
    void perform(MessageType.REORDER_QUEUED_TASKS, { sessionId: editable[0].sessionId, taskIds: ids });
  };
  if (!tasks.length && !failure && !runtimeTaskError) return null;

  return <section className="message-queue" aria-label={labels.queue} data-queued-message>
    <div className="message-queue__card">
      {!!tasks.length && <>
        <div className="message-queue__rail">
          <button type="button" className="message-queue__toggle" aria-label={collapsed ? labels.expand : labels.collapse}
            title={labels.queue} aria-expanded={!collapsed} onClick={() => setCollapsed(value => !value)}>
            <QueueListIcon className="h-3.5 w-3.5" />
            <span className="tabular-nums">{tasks.length}</span>
            {collapsed && <span className="message-queue__summary">{preview(tasks[0])}</span>}
          </button>
          <span className="sr-only" role="status">{labels.queue}: {tasks.length}</span>
          {editable.length > 1 && <button type="button" className="message-queue__icon" title={labels.merge} aria-label={labels.merge}
            disabled={disabled || selected.length < 2}
            onClick={() => void perform(MessageType.MERGE_QUEUED_TASKS, { sessionId: selected[0].sessionId, taskIds: selected.map(task => task.id) })}>
            <ArrowsPointingInIcon className="h-3.5 w-3.5" />
          </button>}
          <button type="button" className="message-queue__icon" title={collapsed ? labels.expand : labels.collapse}
            aria-label={collapsed ? labels.expand : labels.collapse} aria-expanded={!collapsed} onClick={() => setCollapsed(value => !value)}>
            {collapsed ? <ChevronUpIcon className="h-3.5 w-3.5" /> : <ChevronDownIcon className="h-3.5 w-3.5" />}
          </button>
        </div>
        {!collapsed && <ol className="message-queue__list">
          {tasks.map((task, index) => {
            const text = preview(task);
            const locked = disabled || !!task.steering;
            const movableIndex = editable.findIndex(item => item.id === task.id);
            const canSteer = task.state === 'queued' && runtimeTask?.state === 'running'
              && runtimeTask.sessionId === task.sessionId && !recovering && !text.trimStart().startsWith('/');
            const open = openRow === task.id;
            return <li key={task.id} className="message-queue__item" data-queue-task={task.id} data-drop-target={dropId === task.id || undefined}>
              <div className="message-queue__row">
                <span className="message-queue__grip" data-disabled={locked || movableIndex < 0 || undefined}
                  title={labels.drag} aria-hidden="true"
                  onPointerDown={event => {
                    if (locked || movableIndex < 0 || event.button !== 0) return;
                    event.preventDefault();
                    event.currentTarget.setPointerCapture(event.pointerId);
                    drag.current = { id: task.id, startY: event.clientY, target: null };
                  }}
                  onPointerMove={event => {
                    if (!drag.current || Math.abs(event.clientY - drag.current.startY) < 4) return;
                    const list = event.currentTarget.closest('ol');
                    const bounds = list?.getBoundingClientRect();
                    if (bounds && list) {
                      if (event.clientY < bounds.top + 16) list.scrollTop -= 12;
                      if (event.clientY > bounds.bottom - 16) list.scrollTop += 12;
                    }
                    const id = document.elementFromPoint(event.clientX, event.clientY)?.closest('[data-queue-task]')?.getAttribute('data-queue-task');
                    const target = id && id !== drag.current.id && editable.some(item => item.id === id) ? id : null;
                    drag.current.target = target;
                    setDropId(target);
                  }}
                  onPointerUp={() => {
                    if (drag.current?.target) move(drag.current.id, drag.current.target);
                    drag.current = null; setDropId(null);
                  }}
                  onLostPointerCapture={() => { drag.current = null; setDropId(null); }}><Bars2Icon className="h-3 w-3" /></span>
                <button type="button" className="message-queue__number" title={labels.select} aria-label={`${labels.select} ${index + 1}`}
                  aria-pressed={selectedIds.includes(task.id)} disabled={locked || movableIndex < 0}
                  onClick={() => setSelectedIds(previous => previous.includes(task.id) ? previous.filter(id => id !== task.id) : [...previous, task.id])}>
                  {selectedIds.includes(task.id) ? <CheckIcon className="h-3 w-3" /> : index + 1}
                </button>
                <span className="message-queue__preview" title={text}>{text}</span>
                {(task.steering || task.state === 'starting') && <span className="message-queue__activity" role="status"
                  aria-label={task.steering ? labels.delivering : labels.startingHint} title={task.steering ? labels.delivering : labels.startingHint} />}
                <button type="button" className="message-queue__icon" title={labels.actions} aria-label={`${labels.actions} ${index + 1}`}
                  aria-expanded={open} onClick={() => setOpenRow(open ? null : task.id)}><EllipsisHorizontalIcon className="h-3.5 w-3.5" /></button>
                <button type="button" className="message-queue__icon" title={labels.cancel} aria-label={`${labels.cancel} ${index + 1}`} disabled={locked}
                  onClick={() => void perform(task.state === 'queued' ? MessageType.CANCEL_QUEUED_TASK : MessageType.STOP_RUNTIME_TASK, { taskId: task.id })}>
                  <XMarkIcon className="h-3.5 w-3.5" />
                </button>
              </div>
              {open && <div className="message-queue__details">
                <p>{text}</p>
                <div className="message-queue__actions">
                  <button type="button" className="message-queue__icon" title={labels.moveUp} aria-label={labels.moveUp}
                    disabled={locked || movableIndex <= 0} onClick={() => move(task.id, editable[movableIndex - 1].id)}><ChevronUpIcon className="h-3.5 w-3.5" /></button>
                  <button type="button" className="message-queue__icon" title={labels.moveDown} aria-label={labels.moveDown}
                    disabled={locked || movableIndex < 0 || movableIndex === editable.length - 1} onClick={() => move(task.id, editable[movableIndex + 1].id)}><ChevronDownIcon className="h-3.5 w-3.5" /></button>
                  {canSteer && <button type="button" className="message-queue__steer" disabled={locked} title={labels.steerHint}
                    onClick={() => void perform(MessageType.STEER_QUEUED_TASK, { taskId: task.id })}><BoltIcon className="h-3 w-3" />{labels.steer}</button>}
                </div>
              </div>}
            </li>;
          })}
        </ol>}
      </>}
      {runtimeTaskError && <div className="message-queue__error">
        <p role="alert">{labels.loadFailed}</p>
        <button type="button" className="message-queue__steer" onClick={reloadRuntimeTasks}>{labels.retry}</button>
      </div>}
      {failure && <div className="message-queue__error">
        <p role="alert">{failure}</p>
        <button type="button" className="message-queue__icon" title={labels.close} aria-label={labels.close} onClick={() => setFailure(null)}><XMarkIcon className="h-3.5 w-3.5" /></button>
      </div>}
    </div>
  </section>;
}
