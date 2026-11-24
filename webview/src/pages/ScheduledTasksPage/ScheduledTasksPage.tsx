import { useMemo, useState, type FormEvent } from 'react';
import { useNavigate } from 'react-router-dom';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import {
  ArrowPathIcon,
  ChatBubbleLeftRightIcon,
  ClockIcon,
  FolderIcon,
  PauseIcon,
  PencilSquareIcon,
  PlayIcon,
  PlusIcon,
  TrashIcon,
} from '@heroicons/react/24/outline';
import { RailToggleButton } from '@/components/AppShell/RailToggleButton';
import { WindowControls } from '@/components/AppShell/WindowControls';
import { useAppShellOrNull } from '@/components/AppShell/AppShellContext';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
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
const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus';
const FIELD = 'w-full rounded-[8px] border border-border-control bg-surface-overlay px-2.5 py-1.5 text-sm text-text-primary outline-none transition-colors placeholder:text-text-tertiary hover:border-text-tertiary focus:border-border-focus';
/** A row's action: no frame of its own, so five of them read as one quiet line. */
const QUIET = `inline-flex h-[28px] items-center gap-1.5 rounded-[8px] px-2 text-xs text-text-secondary transition-colors hover:bg-surface-hover hover:text-text-primary disabled:opacity-50 disabled:hover:bg-transparent ${FOCUS}`;
const CHIP = `inline-flex h-[26px] items-center rounded-full bg-surface-sunken px-3 text-xs text-text-primary transition-colors hover:bg-surface-hover ${FOCUS}`;
const PRIMARY = `inline-flex h-[32px] shrink-0 items-center gap-1.5 rounded-[8px] bg-accent-primary px-3.5 text-sm font-medium text-accent-primary-fg transition-colors hover:bg-accent-primary-hover disabled:opacity-50 ${FOCUS}`;
const CARD = 'rounded-[12px] border border-border-subtle bg-surface-raised shadow-token-sm';
const LABEL = 'block text-xs font-medium text-text-secondary';
const ICON = 'h-3.5 w-3.5 shrink-0';
const FREQUENCIES = [
  ScheduledRepeatFrequency.DAILY,
  ScheduledRepeatFrequency.WEEKDAYS,
  ScheduledRepeatFrequency.WEEKLY,
  ScheduledRepeatFrequency.HOURLY,
];
/** The permission modes a task can run in, the safest first. */
const MODES = ['plan', 'ask_before_edit', 'bypass'] as const;
type Mode = (typeof MODES)[number];
/** Prompts a new task can start from; the first needs no integration, so the empty page offers it. */
const EXAMPLES = ['dailyChanges', 'prComments', 'worklogs'] as const;
type Example = (typeof EXAMPLES)[number];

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
function TaskForm({ task, example, onDone }: { task?: ScheduledTask; example?: Example; onDone: () => void }) {
  const { t } = useTranslation('tasks');
  const { t: tp } = useTranslation('commandPalette');
  const { send } = useBridge();
  const client = useQueryClient();
  const { projects, projectMeta } = useProjectsList();
  const [name, setName] = useState(task?.title ?? (example ? t(`examples.${example}.name`) : ''));
  const [prompt, setPrompt] = useState(task?.message ?? (example ? t(`examples.${example}.prompt`) : ''));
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
  const fill = (chosen: Example) => {
    setName(t(`examples.${chosen}.name`));
    setPrompt(t(`examples.${chosen}.prompt`));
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
    <form onSubmit={create} aria-label={task ? t('form.editLabel', { name: task.title || t('title') }) : t('new')} className={`space-y-4 p-5 ${CARD}`}>
      {!task && (
        <div className="flex flex-wrap items-center gap-2 text-xs text-text-secondary">
          <span>{t('examples.title')}</span>
          {EXAMPLES.map(id => (
            <button key={id} type="button" className={CHIP} onClick={() => fill(id)}>{t(`examples.${id}.name`)}</button>
          ))}
        </div>
      )}
      <label className="block space-y-1.5">
        <span className={LABEL}>{t('form.name')}</span>
        <input value={name} onChange={event => setName(event.target.value)} maxLength={200} className={FIELD} />
      </label>
      <label className="block space-y-1.5">
        <span className={LABEL}>{t('form.prompt')}</span>
        <textarea value={prompt} onChange={event => setPrompt(event.target.value)} rows={5} className={FIELD} />
      </label>
      <div className="flex flex-wrap items-end gap-3">
        <div className="space-y-1.5">
          <span className={LABEL}>{t('form.repeat')}</span>
          <Select
            value={repeat.choice}
            options={FREQUENCIES.map(frequency => ({ value: frequency, label: tp(`scheduleSend.repeat.${frequency}`) }))}
            onChange={value => setRepeat(draft => ({ ...draft, choice: value as ScheduledRepeatFrequency }))}
            ariaLabel={t('form.repeat')}
            className={`${FIELD} min-w-[160px] text-start`}
          />
        </div>
        {repeat.choice === ScheduledRepeatFrequency.WEEKLY && (
          <div className="space-y-1.5">
            <span className={LABEL}>{t('form.weekday')}</span>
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
          <label className="space-y-1.5">
            <span className={LABEL}>{t('form.minute')}</span>
            <input type="number" min={0} max={59} value={repeat.minute} onChange={event => setRepeat(draft => ({ ...draft, minute: Number(event.target.value) }))} className={`${FIELD} w-24`} />
          </label>
        ) : (
          <label className="space-y-1.5">
            <span className={LABEL}>{t('form.time')}</span>
            <input type="time" value={repeat.time} onChange={event => setRepeat(draft => ({ ...draft, time: event.target.value }))} className={`${FIELD} w-32`} />
          </label>
        )}
        <span className="pb-2 text-xs text-text-tertiary">{repeat.timeZone}</span>
      </div>
      <div className="flex flex-wrap items-end gap-3">
        <div className="min-w-[240px] flex-1 space-y-1.5">
          <span className={LABEL}>{t('form.folder')}</span>
          {task
            ? <p className="break-all py-1.5 text-sm text-text-secondary" title={t('form.folderFixed')}>{task.workingDir ?? '—'}</p>
            : <Select value={folder} options={folders} onChange={setFolder} ariaLabel={t('form.folder')} className={`${FIELD} text-start`} />}
        </div>
        <div className="space-y-1.5">
          <span className={LABEL}>{t('form.mode')}</span>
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
      <div className="flex justify-end gap-2 border-t border-border-subtle pt-4">
        <button type="button" onClick={onDone} className={`inline-flex h-[32px] items-center rounded-[8px] px-3.5 text-sm text-text-secondary transition-colors hover:bg-surface-hover hover:text-text-primary ${FOCUS}`}>{t('form.cancel')}</button>
        <button type="submit" disabled={!valid || busy} className={PRIMARY}>{task ? t('form.save') : t('form.create')}</button>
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
  const { confirm, confirmDialog } = useConfirmDialog();
  const name = task.title || task.message.split('\n')[0].slice(0, 80);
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
  // A repeating task deleted by a slip would be gone with its schedule, so it asks first, as
  // deleting a team, an agent or a workspace does.
  const remove = async () => {
    const sure = await confirm({
      title: t('row.deleteConfirm.title', { name }),
      message: t('row.deleteConfirm.message'),
      confirmLabel: t('row.deleteConfirm.confirm'),
      variant: 'danger',
    });
    if (sure) void act(MessageType.CANCEL_SCHEDULED_MESSAGE);
  };
  const ran = Boolean(task.lastRunAt);
  if (editing) {
    return <li data-task={task.id}><TaskForm task={task} onDone={() => setEditing(false)} /></li>;
  }
  return (
    <li className={`flex gap-3 p-4 transition-colors hover:border-border-default ${CARD}`} data-task={task.id}>
      <span
        aria-hidden="true"
        className={`mt-0.5 grid h-8 w-8 shrink-0 place-items-center rounded-full ${task.paused ? 'bg-surface-sunken text-text-tertiary' : 'bg-accent-primary-subtle text-accent-primary-hover'}`}
      >
        {task.paused ? <PauseIcon className="h-4 w-4" /> : <ClockIcon className="h-4 w-4" />}
      </span>
      <div className="min-w-0 flex-1 space-y-2">
        <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1">
          <h3 className="min-w-0 flex-1 break-words text-sm font-semibold text-text-primary">{name}</h3>
          {task.paused && <span className="rounded-full bg-state-warning-bg px-2 py-0.5 text-caption font-medium text-state-warning-fg">{t('row.paused')}</span>}
        </div>
        {task.title && <p className="line-clamp-2 whitespace-pre-wrap text-xs leading-relaxed text-text-secondary" title={task.message}>{task.message}</p>}
        <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-caption text-text-tertiary">
          <span className="inline-flex items-center gap-1"><ArrowPathIcon className={ICON} aria-hidden="true" />{task.repeat ? formatRepeat(task.repeat, tc, i18n.language) : t('row.once')}</span>
          {!task.paused && <span>{t('row.next', { when: formatAbsolute(task.sendAt) })}</span>}
          {task.workingDir && <span className="inline-flex items-center gap-1" title={task.workingDir}><FolderIcon className={ICON} aria-hidden="true" />{t('row.in', { folder: folderName(task.workingDir) })}</span>}
          {task.inputMode && MODES.includes(task.inputMode as Mode) && <span>{t(`form.modes.${task.inputMode}`)}</span>}
          {task.lastRunAt && <span>{t('row.last', { when: formatAbsolute(task.lastRunAt), status: t(`row.status.${task.lastStatus ?? 'sent'}`) })}</span>}
        </p>
        {error && <p role="alert" className="rounded-[8px] bg-state-error-bg px-2.5 py-1.5 text-xs text-state-error-fg">{error}</p>}
        <div className="-ms-2 flex flex-wrap gap-0.5">
          <button type="button" className={QUIET} disabled={busy} onClick={() => void act(MessageType.RUN_SCHEDULED_MESSAGE, {}, 120_000)}>
            <PlayIcon className={ICON} aria-hidden="true" />{t('row.runNow')}
          </button>
          {task.repeat && (
            <button type="button" className={QUIET} disabled={busy} onClick={() => void act(MessageType.UPDATE_SCHEDULED_MESSAGE, { paused: !task.paused })}>
              {task.paused ? <PlayIcon className={ICON} aria-hidden="true" /> : <PauseIcon className={ICON} aria-hidden="true" />}
              {task.paused ? t('row.resume') : t('row.pause')}
            </button>
          )}
          {/* A message scheduled once is edited in its own chat, where its time is picked. */}
          {task.repeat && (
            <button type="button" className={QUIET} disabled={busy} onClick={() => setEditing(true)}>
              <PencilSquareIcon className={ICON} aria-hidden="true" />{t('row.edit')}
            </button>
          )}
          {ran && task.workingDir && (
            <button type="button" className={QUIET} onClick={() => navigate(withWorkingDir(sessionToPath(task.sessionId), task.workingDir))}>
              <ChatBubbleLeftRightIcon className={ICON} aria-hidden="true" />{t('row.open')}
            </button>
          )}
          <button type="button" className={`${QUIET} ms-auto hover:bg-state-error-bg hover:text-state-error-fg`} disabled={busy} onClick={() => void remove()}>
            <TrashIcon className={ICON} aria-hidden="true" />{t('row.delete')}
          </button>
        </div>
        {confirmDialog}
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
  // The form, opened empty (true) or filled from an example.
  const [adding, setAdding] = useState<false | true | Example>(false);
  const query = useQuery({
    queryKey: QUERY_KEY,
    enabled: isConnected,
    // A run changes a task's next time and last status; the page is not told, so it asks.
    refetchInterval: 30_000,
    queryFn: () => send<{ schedules: Record<string, ScheduledTask[]> }>(MessageType.GET_ALL_SCHEDULED_MESSAGES, {}),
  });
  const tasks = useMemo(() => tasksOf(query.data?.schedules), [query.data]);
  // With no task yet, the way to make one is in the empty state itself, next to an example.
  const empty = Boolean(query.data) && tasks.length === 0;

  return (
    <div className="flex h-full flex-col bg-surface-base">
      <header data-window-drag className="flex h-[44px] shrink-0 items-center gap-2 border-b border-border-default bg-surface-sunken ps-2">
        {showToggle && <RailToggleButton />}
        <h1 className="min-w-0 flex-1 truncate ps-1 text-sm font-semibold text-text-primary">{t('title')}</h1>
        <WindowControls />
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto w-full max-w-3xl space-y-5 px-5 py-6">
          <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
            <p className="min-w-[240px] max-w-[60ch] flex-1 text-sm leading-relaxed text-text-secondary">{t('intro')}</p>
            {!adding && !empty && (
              <button type="button" onClick={() => setAdding(true)} className={PRIMARY}>
                <PlusIcon className="h-4 w-4" strokeWidth={2} aria-hidden="true" />{t('new')}
              </button>
            )}
          </div>
          {adding && <TaskForm example={adding === true ? undefined : adding} onDone={() => setAdding(false)} />}
          {query.error && <p role="alert" className="rounded-[8px] bg-state-error-bg px-3 py-2 text-sm text-state-error-fg">{messageOf(query.error)}</p>}
          {empty && !adding && (
            <div data-tasks-empty className="flex flex-col items-center gap-3 rounded-[12px] border border-dashed border-border-default px-6 py-10 text-center">
              <span aria-hidden="true" className="grid h-10 w-10 place-items-center rounded-full bg-accent-primary-subtle text-accent-primary-hover">
                <ClockIcon className="h-5 w-5" />
              </span>
              <p className="m-0 text-body font-medium text-text-primary">{t('none')}</p>
              <p className="m-0 max-w-[48ch] text-sm text-text-secondary">{t('emptyExample')}</p>
              <div className="mt-1 flex flex-wrap justify-center gap-2">
                <button type="button" onClick={() => setAdding(true)} className={PRIMARY}>
                  <PlusIcon className="h-4 w-4" strokeWidth={2} aria-hidden="true" />{t('new')}
                </button>
                <button type="button" onClick={() => setAdding('dailyChanges')}
                  className={`inline-flex h-[32px] items-center rounded-[8px] border border-border-default px-3.5 text-sm text-text-primary transition-colors hover:bg-surface-hover ${FOCUS}`}>
                  {t('useExample')}
                </button>
              </div>
            </div>
          )}
          <ul className="space-y-2.5">
            {tasks.map(task => <TaskRow key={`${task.sessionId}:${task.id}`} task={task} />)}
          </ul>
        </div>
      </div>
    </div>
  );
}
