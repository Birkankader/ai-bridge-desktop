import { useMemo, useState, type FormEvent } from 'react';
import { useNavigate } from 'react-router-dom';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { RailToggleButton } from '@/components/AppShell/RailToggleButton';
import { WindowControls } from '@/components/AppShell/WindowControls';
import { useAppShellOrNull } from '@/components/AppShell/AppShellContext';
import { Select, type SelectOption } from '@/components/Select';
import { useStaticDocumentTitle } from '@/hooks';
import { useBridge } from '@/hooks/useBridge';
import { displayNameOf, useProjectsList } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { buildRepeat, defaultRepeatDraft, isRepeatValid, repeatDraftFrom, type RepeatDraft } from '@/pages/ChatPage/ChatInput/ScheduleSendPopover/repeat';
import { formatAbsolute, formatRepeat, weekdayName } from '@/pages/ChatPage/ScheduledMessagesPanel/formatSchedule';
import { sessionToPath, withWorkingDir } from '@/router/routes';
import {
  MessageType,
  SCHEDULED_REPEAT_WEEKDAYS,
  ScheduledMessageKind,
  ScheduledRepeatFrequency,
  type ScheduledMessage,
  type ScheduledRepeatWeekday,
} from '@/shared';
import { openChatWithoutFolder } from '@/utils/openChatWithoutFolder';

/** A scheduled message as stored, with the name a task was given. */
export type ScheduledTask = ScheduledMessage & { title?: string };

const QUERY_KEY = [MessageType.GET_ALL_SCHEDULED_MESSAGES];
const NO_FOLDER = '';
const FIELD = 'w-full rounded border border-border-default bg-surface-overlay px-2 py-1.5 text-sm text-text-primary';
const QUIET = 'rounded border border-border-default px-2 py-1 text-xs text-text-primary hover:bg-surface-hover disabled:opacity-50';
const FREQUENCIES = [
  ScheduledRepeatFrequency.DAILY,
  ScheduledRepeatFrequency.WEEKDAYS,
  ScheduledRepeatFrequency.WEEKLY,
  ScheduledRepeatFrequency.HOURLY,
];
/** The permission modes a task can run in, the safest first. */
const MODES = ['plan', 'ask_before_edit', 'bypass'] as const;
type Mode = (typeof MODES)[number];

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Every chat's user-scheduled messages, the ones a chat scheduled for itself included: a task
 * (it has a name) first, then by its next run.
 */
export function tasksOf(schedules: Record<string, ScheduledTask[]> | undefined): ScheduledTask[] {
  const all = Object.values(schedules ?? {}).flat()
    .filter(each => each && each.kind === ScheduledMessageKind.USER_SCHEDULED);
  return all.sort((a, b) => Number(Boolean(b.title)) - Number(Boolean(a.title)) || a.sendAt.localeCompare(b.sendAt));
}

function folderName(path: string): string {
  return path.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || path;
}

/**
 * The form a task is made with, and edited with when [task] is given. An edit changes the task in
 * place: the same reservation in the same chat, so what the chat remembers stays. The folder is
 * where that chat lives, so an edit cannot move it.
 */
function TaskForm({ task, onDone }: { task?: ScheduledTask; onDone: () => void }) {
  const { t } = useTranslation('tasks');
  const { t: tp } = useTranslation('commandPalette');
  const { send } = useBridge();
  const client = useQueryClient();
  const { projects, projectMeta } = useProjectsList();
  const [name, setName] = useState(task?.title ?? '');
  const [prompt, setPrompt] = useState(task?.message ?? '');
  const [folder, setFolder] = useState(NO_FOLDER);
  const [mode, setMode] = useState<Mode>(() => (MODES.includes(task?.inputMode as Mode) ? task!.inputMode as Mode : 'plan'));
  const [repeat, setRepeat] = useState<RepeatDraft>(() => (task
    ? repeatDraftFrom(task)
    : { ...defaultRepeatDraft(), choice: ScheduledRepeatFrequency.WEEKDAYS }));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const folders = useMemo<SelectOption[]>(() => [
    { value: NO_FOLDER, label: t('form.noFolder'), italic: true },
    ...projects.map(project => ({ value: project.path, label: `${displayNameOf(project, projectMeta)} · ${project.path}` })),
  ], [projects, projectMeta, t]);
  const fill = (example: 'prComments' | 'worklogs') => {
    setName(t(`examples.${example}.name`));
    setPrompt(t(`examples.${example}.prompt`));
  };
  const valid = prompt.trim() !== '' && isRepeatValid(repeat) && repeat.choice !== 'none';

  const create = async (event: FormEvent) => {
    event.preventDefault();
    if (!valid || busy) return;
    setBusy(true);
    setError('');
    try {
      if (task) {
        await send(MessageType.UPDATE_SCHEDULED_MESSAGE, {
          sessionId: task.sessionId,
          id: task.id,
          message: prompt.trim(),
          // An emptied name takes the name away.
          title: name.trim() || null,
          repeat: buildRepeat(repeat),
          inputMode: mode,
        });
        await client.invalidateQueries({ queryKey: QUERY_KEY });
        onDone();
        return;
      }
      // With no project the task runs where chats without a folder live.
      let workingDir = folder;
      if (!workingDir) {
        await openChatWithoutFolder(send, path => { workingDir = path; });
        if (!workingDir) throw new Error(t('form.noChatFolder'));
      }
      await send(MessageType.SCHEDULE_MESSAGE, {
        // A chat of its own: the first run starts it, and every later run goes on in it.
        sessionId: crypto.randomUUID(),
        message: prompt.trim(),
        title: name.trim() || undefined,
        kind: ScheduledMessageKind.USER_SCHEDULED,
        repeat: buildRepeat(repeat),
        workingDir,
        inputMode: mode,
      });
      await client.invalidateQueries({ queryKey: QUERY_KEY });
      onDone();
    } catch (caught) {
      setError(messageOf(caught));
      setBusy(false);
    }
  };

  return (
    <form onSubmit={create} aria-label={task ? t('form.editLabel', { name: task.title || t('title') }) : t('new')} className="space-y-3 rounded-lg border border-border-default bg-surface-raised p-4">
      {!task && (
        <div className="flex flex-wrap items-center gap-2 text-xs text-text-secondary">
          <span>{t('examples.title')}</span>
          <button type="button" className={QUIET} onClick={() => fill('prComments')}>{t('examples.prComments.name')}</button>
          <button type="button" className={QUIET} onClick={() => fill('worklogs')}>{t('examples.worklogs.name')}</button>
        </div>
      )}
      <label className="block space-y-1">
        <span className="text-xs font-medium text-text-secondary">{t('form.name')}</span>
        <input value={name} onChange={event => setName(event.target.value)} maxLength={200} className={FIELD} />
      </label>
      <label className="block space-y-1">
        <span className="text-xs font-medium text-text-secondary">{t('form.prompt')}</span>
        <textarea value={prompt} onChange={event => setPrompt(event.target.value)} rows={5} className={FIELD} />
      </label>
      <div className="flex flex-wrap items-end gap-3">
        <div className="space-y-1">
          <span className="block text-xs font-medium text-text-secondary">{t('form.repeat')}</span>
          <Select
            value={repeat.choice}
            options={FREQUENCIES.map(frequency => ({ value: frequency, label: tp(`scheduleSend.repeat.${frequency}`) }))}
            onChange={value => setRepeat(draft => ({ ...draft, choice: value as ScheduledRepeatFrequency }))}
            ariaLabel={t('form.repeat')}
            className={`${FIELD} min-w-[160px] text-start`}
          />
        </div>
        {repeat.choice === ScheduledRepeatFrequency.WEEKLY && (
          <div className="space-y-1">
            <span className="block text-xs font-medium text-text-secondary">{t('form.weekday')}</span>
            <Select
              value={repeat.weekday}
              options={SCHEDULED_REPEAT_WEEKDAYS.map(day => ({ value: day, label: weekdayName(day) }))}
              onChange={value => setRepeat(draft => ({ ...draft, weekday: value as ScheduledRepeatWeekday }))}
              ariaLabel={t('form.weekday')}
              className={`${FIELD} min-w-[140px] text-start`}
            />
          </div>
        )}
        {repeat.choice === ScheduledRepeatFrequency.HOURLY ? (
          <label className="space-y-1">
            <span className="block text-xs font-medium text-text-secondary">{t('form.minute')}</span>
            <input type="number" min={0} max={59} value={repeat.minute} onChange={event => setRepeat(draft => ({ ...draft, minute: Number(event.target.value) }))} className={`${FIELD} w-24`} />
          </label>
        ) : (
          <label className="space-y-1">
            <span className="block text-xs font-medium text-text-secondary">{t('form.time')}</span>
            <input type="time" value={repeat.time} onChange={event => setRepeat(draft => ({ ...draft, time: event.target.value }))} className={`${FIELD} w-32`} />
          </label>
        )}
        <span className="pb-2 text-xs text-text-tertiary">{repeat.timeZone}</span>
      </div>
      <div className="flex flex-wrap items-end gap-3">
        <div className="min-w-[240px] flex-1 space-y-1">
          <span className="block text-xs font-medium text-text-secondary">{t('form.folder')}</span>
          {task
            ? <p className="break-all py-1.5 text-sm text-text-secondary" title={t('form.folderFixed')}>{task.workingDir ?? '—'}</p>
            : <Select value={folder} options={folders} onChange={setFolder} ariaLabel={t('form.folder')} className={`${FIELD} text-start`} />}
        </div>
        <div className="space-y-1">
          <span className="block text-xs font-medium text-text-secondary">{t('form.mode')}</span>
          <Select
            value={mode}
            options={MODES.map(each => ({ value: each, label: t(`form.modes.${each}`) }))}
            onChange={value => setMode(value as Mode)}
            ariaLabel={t('form.mode')}
            className={`${FIELD} min-w-[200px] text-start`}
          />
        </div>
      </div>
      {error && <p role="alert" className="whitespace-pre-wrap text-sm text-state-error-fg">{error}</p>}
      <div className="flex justify-end gap-2">
        <button type="button" onClick={onDone} className="rounded px-3 py-1.5 text-sm text-text-secondary hover:bg-surface-hover">{t('form.cancel')}</button>
        <button type="submit" disabled={!valid || busy} className="rounded bg-accent-primary px-3 py-1.5 text-sm text-accent-primary-fg hover:bg-accent-primary-hover disabled:opacity-50">{task ? t('form.save') : t('form.create')}</button>
      </div>
    </form>
  );
}

function TaskRow({ task }: { task: ScheduledTask }) {
  const { t, i18n } = useTranslation('tasks');
  const { t: tc } = useTranslation('chat');
  const { send } = useBridge();
  const client = useQueryClient();
  const navigate = useNavigate();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [editing, setEditing] = useState(false);
  const act = async (type: MessageType, payload: Record<string, unknown> = {}, timeout?: number) => {
    setBusy(true);
    setError('');
    try {
      await send(type, { sessionId: task.sessionId, id: task.id, ...payload }, timeout ? { timeout } : undefined);
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setBusy(false);
      void client.invalidateQueries({ queryKey: QUERY_KEY });
    }
  };
  const ran = Boolean(task.lastRunAt);
  if (editing) {
    return <li data-task={task.id}><TaskForm task={task} onDone={() => setEditing(false)} /></li>;
  }
  return (
    <li className="space-y-1.5 rounded-lg border border-border-subtle bg-surface-raised p-3" data-task={task.id}>
      <div className="flex flex-wrap items-baseline gap-x-3">
        <h3 className="min-w-0 flex-1 break-words text-sm font-semibold text-text-primary">{task.title || task.message.split('\n')[0].slice(0, 80)}</h3>
        {task.paused && <span className="rounded bg-state-warning-bg px-1.5 py-0.5 text-[11px] text-state-warning-fg">{t('row.paused')}</span>}
      </div>
      {task.title && <p className="line-clamp-2 whitespace-pre-wrap text-xs text-text-secondary" title={task.message}>{task.message}</p>}
      <p className="flex flex-wrap gap-x-3 text-[11px] text-text-tertiary">
        <span>{task.repeat ? formatRepeat(task.repeat, tc, i18n.language) : t('row.once')}</span>
        {!task.paused && <span>{t('row.next', { when: formatAbsolute(task.sendAt) })}</span>}
        {task.workingDir && <span title={task.workingDir}>{t('row.in', { folder: folderName(task.workingDir) })}</span>}
        {task.inputMode && MODES.includes(task.inputMode as Mode) && <span>{t(`form.modes.${task.inputMode}`)}</span>}
        {task.lastRunAt && <span>{t('row.last', { when: formatAbsolute(task.lastRunAt), status: t(`row.status.${task.lastStatus ?? 'sent'}`) })}</span>}
      </p>
      {error && <p role="alert" className="text-xs text-state-error-fg">{error}</p>}
      <div className="flex flex-wrap gap-1.5">
        <button type="button" className={QUIET} disabled={busy} onClick={() => void act(MessageType.RUN_SCHEDULED_MESSAGE, {}, 120_000)}>{t('row.runNow')}</button>
        {task.repeat && (
          <button type="button" className={QUIET} disabled={busy} onClick={() => void act(MessageType.UPDATE_SCHEDULED_MESSAGE, { paused: !task.paused })}>
            {task.paused ? t('row.resume') : t('row.pause')}
          </button>
        )}
        {/* A message scheduled once is edited in its own chat, where its time is picked. */}
        {task.repeat && <button type="button" className={QUIET} disabled={busy} onClick={() => setEditing(true)}>{t('row.edit')}</button>}
        {ran && task.workingDir && (
          <button type="button" className={QUIET} onClick={() => navigate(withWorkingDir(sessionToPath(task.sessionId), task.workingDir))}>{t('row.open')}</button>
        )}
        <button type="button" className={`${QUIET} text-state-error-fg`} disabled={busy} onClick={() => void act(MessageType.CANCEL_SCHEDULED_MESSAGE)}>{t('row.delete')}</button>
      </div>
    </li>
  );
}

/**
 * Scheduled tasks: prompts that run on a timer, each in a chat of its own. A page of the app
 * shell that belongs to no project. A task is a repeating scheduled message with a name: the core
 * sends it at its time with no window, and what the chat then needs from the user (an approval, a
 * question) waits in that chat.
 */
export function ScheduledTasksPage() {
  const { t } = useTranslation('tasks');
  useStaticDocumentTitle(t('title'));
  const shell = useAppShellOrNull();
  const showToggle = shell !== null && (!shell.railVisible || shell.narrow);
  const { send, isConnected } = useBridge();
  const [adding, setAdding] = useState(false);
  const query = useQuery({
    queryKey: QUERY_KEY,
    enabled: isConnected,
    // A run changes a task's next time and last status; the page is not told, so it asks.
    refetchInterval: 30_000,
    queryFn: () => send<{ schedules: Record<string, ScheduledTask[]> }>(MessageType.GET_ALL_SCHEDULED_MESSAGES, {}),
  });
  const tasks = useMemo(() => tasksOf(query.data?.schedules), [query.data]);

  return (
    <div className="flex h-full flex-col bg-surface-base">
      <header data-window-drag className="flex h-[44px] shrink-0 items-center gap-2 border-b border-border-default bg-surface-sunken ps-2">
        {showToggle && <RailToggleButton />}
        <h1 className="min-w-0 flex-1 truncate ps-1 text-sm font-semibold text-text-primary">{t('title')}</h1>
        <WindowControls />
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto w-full max-w-3xl space-y-4 px-4 py-5">
          <p className="text-sm text-text-secondary">{t('intro')}</p>
          {adding
            ? <TaskForm onDone={() => setAdding(false)} />
            : <button type="button" onClick={() => setAdding(true)} className="rounded bg-accent-primary px-3 py-1.5 text-sm text-accent-primary-fg hover:bg-accent-primary-hover">{t('new')}</button>}
          {query.error && <p role="alert" className="text-sm text-state-error-fg">{messageOf(query.error)}</p>}
          {query.data && tasks.length === 0 && <p className="text-sm text-text-tertiary">{t('none')}</p>}
          <ul className="space-y-2">
            {tasks.map(task => <TaskRow key={`${task.sessionId}:${task.id}`} task={task} />)}
          </ul>
        </div>
      </div>
    </div>
  );
}
