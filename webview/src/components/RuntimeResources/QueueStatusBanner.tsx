import { useId, useRef, useState, type KeyboardEvent } from 'react';
import { ArrowUpIcon, ArrowsPointingInIcon, Bars2Icon, CheckIcon, ChevronDownIcon, ChevronUpIcon, EllipsisHorizontalIcon, PencilIcon, QueueListIcon, StopIcon, XMarkIcon } from '@heroicons/react/20/solid';
import { useChatStreamContext, useChatStreamMessages } from '@/contexts/ChatStreamContext';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, type HeldMessage, type RuntimeTask } from '@/shared';
import { useEscapeLayer } from '@/components/escapeLayer';
import { cn } from '@/utils/cn';
import { useRuntimeLabels } from './labels';
import { getTextContent } from '@/types';
import { parseUserContent } from '@/pages/ChatPage/message-renderers/utils/parseUserContent';
import './queue.css';

const focusRing = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';
const iconButton = cn('message-queue__icon inline-flex h-[24px] w-[24px] shrink-0 items-center justify-center rounded-[6px] text-text-tertiary',
  'hover:bg-surface-hover hover:text-text-primary disabled:cursor-default disabled:opacity-40 disabled:hover:bg-transparent disabled:hover:text-text-tertiary', focusRing);
const textButton = cn('inline-flex h-[24px] shrink-0 items-center gap-[4px] rounded-[6px] px-[8px] text-[0.923rem] text-text-secondary',
  'hover:bg-surface-hover hover:text-text-primary disabled:cursor-default disabled:opacity-40 disabled:hover:bg-transparent', focusRing);

const NEWLINE = /\n/;

/** What the core says when the message started before an edit reached it. */
const LEFT_THE_QUEUE = 'The message has already left the queue.';

/** Enter saves, Shift+Enter adds a line and Escape cancels, like the composer's own keys. */
function editKeys(save: () => void, cancel: () => void) {
  return (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      cancel();
    } else if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing && event.keyCode !== 229) {
      event.preventDefault();
      save();
    }
  };
}

function EditBox({ label, text, onChange, onSave, onCancel }: { label: string; text: string; onChange: (text: string) => void; onSave: () => void; onCancel: () => void }) {
  return <textarea autoFocus aria-label={label} dir="auto" rows={Math.min(6, Math.max(2, text.split(NEWLINE).length))} value={text}
    onChange={event => onChange(event.target.value)} onKeyDown={editKeys(onSave, onCancel)}
    className={cn('message-queue__edit min-w-0 flex-1 resize-none rounded-[6px] border border-border-default bg-surface-base px-[6px] py-[4px] text-start text-[0.9615rem] text-text-primary', focusRing)} />;
}

/**
 * The messages waiting while a turn runs, in a slim bar right above the composer (the house style
 * of the changes bar): a header with the count that folds the list away, and one quiet row per
 * message. A row's actions show on hover and keyboard focus: **Send now**, the details (the whole
 * text, Edit, Stop and send, Move up and Move down) and remove. Rows are dragged by the grip and
 * picked by their number to merge them.
 *
 * A built-in chat that had messages waiting when AI Bridge closed lists them below, as **held**
 * messages: nothing sends them by itself, and each can be sent, edited and then sent, or removed.
 */
export function QueueStatusBanner() {
  const { runtimeTask, pendingTasks, queuedMessages, heldMessages: heldFromChat, sendHeldMessage, restoreToComposer, apiRecoveryStatus, runtimeTaskError, reloadRuntimeTasks } = useChatStreamContext();
  const heldMessages: HeldMessage[] = heldFromChat ?? [];
  const messages = useChatStreamMessages();
  const { send, isConnected } = useBridgeContext();
  const labels = useRuntimeLabels();
  const listId = useId();
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const [collapsed, setCollapsed] = useState(false);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [openRow, setOpenRow] = useState<string | null>(null);
  const drag = useRef<{ id: string; startY: number; target: string | null } | null>(null);
  const [dropId, setDropId] = useState<string | null>(null);
  // The text of a waiting message being edited, and of a held one (kept here until it is sent).
  const [editing, setEditing] = useState<{ id: string; text: string } | null>(null);
  const [heldEdit, setHeldEdit] = useState<{ id: string; text: string } | null>(null);
  const [heldTexts, setHeldTexts] = useState<Record<string, string>>({});
  const [heldBusy, setHeldBusy] = useState(false);
  const heldBusyRef = useRef(false);
  const tasks = (pendingTasks.length ? pendingTasks : runtimeTask && ['queued', 'starting'].includes(runtimeTask.state) ? [runtimeTask] : []).filter(task => !task.native?.nativeTaskId);
  // Escape cancels an edit; the composer's Escape (stop the reply) stands aside meanwhile. Only an
  // editor that is on screen counts: a message that started or was sent elsewhere takes its row, and
  // with it the claim on Escape, away.
  const editorOpen = (editing !== null && tasks.some(task => task.id === editing.id))
    || (heldEdit !== null && heldMessages.some(held => held.userMessageId === heldEdit.id));
  useEscapeLayer(editorOpen);
  const editable = tasks.filter(task => task.state === 'queued' && !task.steering && task.userMessageId);
  const selected = editable.filter(task => selectedIds.includes(task.id));
  // Picking rows only means something when there are two to merge.
  const selectable = editable.length > 1;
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
  // The text as it was sent, which is what an edit starts from.
  const rawText = (task: RuntimeTask) => {
    const queued = queuedMessages.find(message => message.userMessageId === task.userMessageId && message.sessionId === task.sessionId);
    const row = messages.find(message => message.uuid === task.userMessageId);
    return queued?.content ?? (row ? getTextContent(row) : '');
  };
  // The editor unmounts when it closes, which would drop focus to the page: it goes back to the row.
  const focusRow = (selector: string) => queueMicrotask(() => {
    const target = document.querySelector<HTMLElement>(selector);
    target?.focus();
  });
  const closeEdit = (id: string) => { setEditing(null); focusRow(`[data-queue-task="${id}"] button[aria-expanded]`); };
  const saveEdit = async (task: RuntimeTask) => {
    if (!editing || editing.id !== task.id || busyRef.current || isConnected === false) return;
    const { text } = editing;
    busyRef.current = true;
    setBusy(true);
    setFailure(null);
    try {
      await send(MessageType.UPDATE_QUEUED_TASK, { taskId: task.id, content: text });
      closeEdit(task.id);
    } catch (reason) {
      const message = reason instanceof Error ? reason.message : String(reason);
      if (message === LEFT_THE_QUEUE) {
        // It started before the edit arrived: what was typed is not lost. It goes to the composer
        // when that is empty, and to the clipboard when it is not.
        const placed = restoreToComposer?.(text) ?? false;
        const copied = placed ? false : await navigator.clipboard?.writeText(text).then(() => true, () => false) ?? false;
        setFailure(placed ? labels.editStarted : copied ? labels.editStartedCopied : message);
        closeEdit(task.id);
      } else {
        setFailure(message);
      }
    } finally { busyRef.current = false; setBusy(false); }
  };
  const sendHeld = async (batch: HeldMessage[]) => {
    if (heldBusyRef.current || !sendHeldMessage) return;
    heldBusyRef.current = true;
    setHeldBusy(true);
    try {
      // One after the other, in order: a refused one stops the rest, and nothing is sent twice.
      for (const held of batch) {
        if (!await sendHeldMessage(held, heldTexts[held.userMessageId])) break;
      }
    } finally { heldBusyRef.current = false; setHeldBusy(false); }
  };
  const closeHeldEdit = () => {
    if (heldEdit) focusRow(`[data-held-message="${heldEdit.id}"] button[aria-label^="${labels.edit}"]`);
    setHeldEdit(null);
  };
  const saveHeldEdit = () => {
    if (heldEdit && heldEdit.text.trim()) {
      const { id, text } = heldEdit;
      setHeldTexts(previous => ({ ...previous, [id]: text }));
    }
    closeHeldEdit();
  };
  const heldPreview = (held: HeldMessage) => parseUserContent(heldTexts[held.userMessageId] ?? held.content).text || labels.queuedAttachment;
  if (!tasks.length && !heldMessages.length && !failure && !runtimeTaskError) return null;
  const toggleLabel = collapsed ? labels.expand : labels.collapse;

  return <section className="message-queue mb-[8px] overflow-hidden rounded-[9px] border border-border-default bg-surface-raised text-[1rem]"
    aria-label={labels.queue} data-queued-message>
    {!!tasks.length && <>
      <div className="flex h-[34px] items-center gap-[4px] px-[6px]">
        <button type="button" aria-label={toggleLabel} title={toggleLabel} aria-expanded={!collapsed} aria-controls={collapsed ? undefined : listId}
          onClick={() => setCollapsed(value => !value)}
          className={cn('flex h-[28px] min-w-0 flex-1 items-center gap-[8px] rounded-md ps-[6px] pe-[4px] text-start hover:bg-surface-hover', focusRing)}>
          <QueueListIcon className="h-[16px] w-[16px] shrink-0 text-text-secondary" aria-hidden="true" />
          <span className="shrink-0 text-text-primary">{labels.queue}</span>
          <span className="shrink-0 rounded-full bg-surface-hover px-[7px] text-[0.846rem] leading-[18px] tabular-nums text-text-secondary">{tasks.length}</span>
          {collapsed && <span dir="auto" className="min-w-0 truncate text-[0.9615rem] text-text-tertiary">{preview(tasks[0])}</span>}
          <ChevronDownIcon aria-hidden="true"
            className={cn('ms-auto h-[14px] w-[14px] shrink-0 text-text-tertiary transition-transform', !collapsed && 'rotate-180')} />
        </button>
        <span className="sr-only" role="status">{labels.queue}: {tasks.length}</span>
        {selectable && !collapsed && <button type="button" className={iconButton} title={labels.merge} aria-label={labels.merge}
          disabled={disabled || selected.length < 2}
          onClick={() => void perform(MessageType.MERGE_QUEUED_TASKS, { sessionId: selected[0].sessionId, taskIds: selected.map(task => task.id) })}>
          <ArrowsPointingInIcon className="h-[14px] w-[14px]" />
        </button>}
      </div>
      {!collapsed && <ol id={listId} className="message-queue__list m-0 list-none border-t border-border-subtle p-[4px]">
        {tasks.map((task, index) => {
          const text = preview(task);
          const locked = disabled || !!task.steering;
          const movableIndex = editable.findIndex(item => item.id === task.id);
          const movable = !locked && movableIndex >= 0;
          const draggable = movable && selectable;
          // A message already on its way has nothing left to send now.
          const canSteer = task.state === 'queued' && !task.steering && runtimeTask?.state === 'running'
            && runtimeTask.sessionId === task.sessionId && !recovering && !text.trimStart().startsWith('/');
          const open = openRow === task.id;
          const canEdit = !locked && movableIndex >= 0;
          const isEditing = editing?.id === task.id;
          // Stops the reply that runs in this chat and starts this message: only while one runs.
          const canInterrupt = canEdit && runtimeTask?.state === 'running' && runtimeTask.sessionId === task.sessionId
            && !text.trimStart().startsWith('/');
          const picked = selectedIds.includes(task.id);
          const activity = task.steering ? labels.delivering : task.state === 'starting' ? labels.starting : null;
          const remove = task.state === 'queued' ? labels.remove : labels.stop;
          return <li key={task.id} data-queue-task={task.id} data-drop-target={dropId === task.id || undefined} data-open={open || undefined}
            className="message-queue__item group rounded-[7px] hover:bg-surface-hover focus-within:bg-surface-hover data-[open]:bg-surface-hover">
            <div className={cn('message-queue__row relative flex min-h-[32px] gap-[6px] pe-[4px]', open ? 'items-start py-[4px]' : 'items-center')}>
              <span className="message-queue__grip flex h-[24px] w-[14px] shrink-0 items-center justify-center text-text-tertiary"
                data-disabled={!draggable || undefined} title={labels.drag} aria-hidden="true"
                onPointerDown={event => {
                  if (!draggable || event.button !== 0) return;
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
                onLostPointerCapture={() => { drag.current = null; setDropId(null); }}><Bars2Icon className="h-[12px] w-[12px]" /></span>
              {selectable && (movableIndex >= 0
                ? <button type="button" title={labels.select} aria-label={`${labels.select} ${index + 1}`} aria-pressed={picked} disabled={!movable}
                  onClick={() => setSelectedIds(previous => previous.includes(task.id) ? previous.filter(id => id !== task.id) : [...previous, task.id])}
                  className={cn('inline-flex h-[18px] min-w-[18px] shrink-0 items-center justify-center rounded-[5px] border px-[3px] text-[0.8077rem] tabular-nums',
                    picked ? 'border-text-link bg-accent-primary-subtle text-text-link' : 'border-transparent text-text-tertiary hover:border-border-default hover:text-text-primary',
                    'disabled:cursor-default disabled:opacity-40', focusRing)}>
                  {picked ? <CheckIcon className="h-[12px] w-[12px]" aria-hidden="true" /> : index + 1}
                </button>
                : <span aria-hidden="true" className="inline-flex h-[18px] min-w-[18px] shrink-0 items-center justify-center text-[0.8077rem] tabular-nums text-text-tertiary">{index + 1}</span>)}
              {/* An open row shows the whole message where its first line was. */}
              {isEditing
                ? <EditBox label={labels.editLabel} text={editing.text} onChange={value => setEditing({ id: task.id, text: value })}
                  onSave={() => void saveEdit(task)} onCancel={() => closeEdit(task.id)} />
                : <span dir="auto" title={open ? undefined : text} className={cn('min-w-0 flex-1 text-start text-[0.9615rem] text-text-primary',
                  open ? 'message-queue__text whitespace-pre-wrap py-[2px] [overflow-wrap:anywhere]' : 'truncate')}>{text}</span>}
              {activity && <span role="status" aria-label={activity} title={activity}
                className="inline-flex shrink-0 items-center gap-[6px] text-[0.923rem] text-text-secondary">
                <span aria-hidden="true" className="h-[6px] w-[6px] rounded-full bg-text-link motion-safe:animate-pulse" />
                <span aria-hidden="true">{activity}</span>
              </span>}
              {!isEditing && <div className="message-queue__actions flex shrink-0 items-center gap-[2px]">
                {canSteer && <button type="button" disabled={locked} title={labels.steerHint}
                  onClick={() => void perform(MessageType.STEER_QUEUED_TASK, { taskId: task.id })}
                  className={cn('me-[2px] inline-flex h-[24px] shrink-0 items-center gap-[4px] rounded-[6px] bg-accent-primary-subtle px-[8px] text-[0.923rem] font-semibold text-text-link',
                    'hover:bg-surface-pressed disabled:cursor-default disabled:opacity-40', focusRing)}>
                  <ArrowUpIcon className="h-[13px] w-[13px]" aria-hidden="true" />{labels.steer}
                </button>}
                <button type="button" className={iconButton} title={labels.actions} aria-label={`${labels.actions} ${index + 1}`}
                  aria-expanded={open} onClick={() => setOpenRow(open ? null : task.id)}><EllipsisHorizontalIcon className="h-[16px] w-[16px]" /></button>
                <button type="button" className={iconButton} title={remove} aria-label={`${remove} ${index + 1}`} disabled={locked}
                  onClick={() => void perform(task.state === 'queued' ? MessageType.CANCEL_QUEUED_TASK : MessageType.STOP_RUNTIME_TASK, { taskId: task.id })}>
                  <XMarkIcon className="h-[15px] w-[15px]" />
                </button>
              </div>}
            </div>
            {isEditing && <div className="flex items-center gap-[2px] pb-[4px] ps-[36px]">
                <button type="button" className={cn(textButton, 'text-text-link')} disabled={disabled} onClick={() => void saveEdit(task)}>
                  <CheckIcon className="h-[14px] w-[14px]" aria-hidden="true" />{labels.save}</button>
                <button type="button" className={textButton} onClick={() => closeEdit(task.id)}>{labels.cancelEdit}</button>
            </div>}
            {open && !isEditing && movableIndex >= 0 && <div className="flex flex-wrap items-center gap-[2px] pb-[4px] ps-[36px]">
                <button type="button" className={textButton} disabled={!canEdit}
                  onClick={() => setEditing({ id: task.id, text: rawText(task) })}><PencilIcon className="h-[13px] w-[13px]" aria-hidden="true" />{labels.edit}</button>
                {canInterrupt && <button type="button" className={textButton} disabled={locked} title={labels.interruptHint}
                  onClick={() => void perform(MessageType.INTERRUPT_WITH_QUEUED_TASK, { taskId: task.id })}><StopIcon className="h-[13px] w-[13px]" aria-hidden="true" />{labels.interrupt}</button>}
                {selectable && <>
                  <button type="button" className={textButton} disabled={!movable || movableIndex <= 0}
                    onClick={() => move(task.id, editable[movableIndex - 1].id)}><ChevronUpIcon className="h-[14px] w-[14px]" aria-hidden="true" />{labels.moveUp}</button>
                  <button type="button" className={textButton} disabled={!movable || movableIndex === editable.length - 1}
                    onClick={() => move(task.id, editable[movableIndex + 1].id)}><ChevronDownIcon className="h-[14px] w-[14px]" aria-hidden="true" />{labels.moveDown}</button>
                </>}
            </div>}
          </li>;
        })}
      </ol>}
    </>}
    {!!heldMessages.length && <div data-held-messages className={cn('border-t border-border-subtle', !tasks.length && 'border-t-0')}>
      <div className="flex h-[34px] items-center gap-[8px] px-[12px]">
        <span className="min-w-0 truncate text-text-primary" title={labels.heldHint}>{labels.held}</span>
        <span className="shrink-0 rounded-full bg-surface-hover px-[7px] text-[0.846rem] leading-[18px] tabular-nums text-text-secondary">{heldMessages.length}</span>
        <span className="sr-only" role="status">{labels.held}: {heldMessages.length}</span>
        <button type="button" className={cn(textButton, 'ms-auto')} disabled={heldBusy || isConnected === false || !sendHeldMessage}
          onClick={() => void sendHeld(heldMessages)}>{labels.sendAllHeld}</button>
      </div>
      <p className="m-0 px-[12px] pb-[4px] text-[0.846rem] text-text-tertiary">{labels.heldHint}</p>
      <ol className="message-queue__list m-0 list-none border-t border-border-subtle p-[4px]">
        {heldMessages.map((held, index) => {
          const editingHeld = heldEdit?.id === held.userMessageId;
          return <li key={held.userMessageId} data-held-message={held.userMessageId} className="rounded-[7px] hover:bg-surface-hover focus-within:bg-surface-hover">
            <div className={cn('flex min-h-[32px] gap-[6px] ps-[8px] pe-[4px]', editingHeld ? 'items-start py-[4px]' : 'items-center')}>
              {editingHeld
                ? <EditBox label={labels.editLabel} text={heldEdit.text} onChange={value => setHeldEdit({ id: held.userMessageId, text: value })}
                  onSave={saveHeldEdit} onCancel={closeHeldEdit} />
                : <span dir="auto" title={heldPreview(held)} className="min-w-0 flex-1 truncate text-start text-[0.9615rem] text-text-primary">{heldPreview(held)}</span>}
              <div className="flex shrink-0 items-center gap-[2px]">
                {editingHeld
                  ? <>
                    <button type="button" className={cn(textButton, 'text-text-link')} onClick={saveHeldEdit}>{labels.save}</button>
                    <button type="button" className={textButton} onClick={closeHeldEdit}>{labels.cancelEdit}</button>
                  </>
                  : <>
                    <button type="button" className={cn(textButton, 'font-semibold text-text-link')} aria-label={`${labels.sendHeld} ${index + 1}`}
                      disabled={heldBusy || isConnected === false || !sendHeldMessage} onClick={() => void sendHeld([held])}>
                      <ArrowUpIcon className="h-[13px] w-[13px]" aria-hidden="true" />{labels.sendHeld}</button>
                    <button type="button" className={iconButton} title={labels.edit} aria-label={`${labels.edit} ${index + 1}`} disabled={heldBusy}
                      onClick={() => setHeldEdit({ id: held.userMessageId, text: heldTexts[held.userMessageId] ?? held.content })}>
                      <PencilIcon className="h-[14px] w-[14px]" /></button>
                    <button type="button" className={iconButton} title={labels.removeHeld} aria-label={`${labels.removeHeld} ${index + 1}`} disabled={disabled || heldBusy}
                      onClick={() => void perform(MessageType.DELETE_NATIVE_HELD_MESSAGE, { sessionId: held.sessionId, userMessageId: held.userMessageId })}>
                      <XMarkIcon className="h-[15px] w-[15px]" /></button>
                  </>}
              </div>
            </div>
          </li>;
        })}
      </ol>
    </div>}
    {runtimeTaskError && <div className="flex items-center gap-[8px] border-t border-border-subtle px-[12px] py-[6px] text-[0.923rem] text-state-error-fg first:border-t-0">
      <p role="alert" className="m-0 min-w-0 flex-1 [overflow-wrap:anywhere]">{labels.loadFailed}</p>
      <button type="button" className={textButton} onClick={reloadRuntimeTasks}>{labels.retry}</button>
    </div>}
    {failure && <div className="flex items-start gap-[8px] border-t border-border-subtle px-[12px] py-[6px] text-[0.923rem] text-state-error-fg first:border-t-0">
      <p role="alert" className="m-0 min-w-0 flex-1 [overflow-wrap:anywhere]">{failure}</p>
      <button type="button" className={iconButton} title={labels.close} aria-label={labels.close} onClick={() => setFailure(null)}><XMarkIcon className="h-[15px] w-[15px]" /></button>
    </div>}
  </section>;
}
