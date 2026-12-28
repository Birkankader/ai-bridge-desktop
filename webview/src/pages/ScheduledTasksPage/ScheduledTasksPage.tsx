import { useEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import { useScheduledMessagesOrNull } from '@/contexts/ScheduledMessagesContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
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
import { PageHeader } from '@/components/AppShell/PageHeader';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { Select, type SelectOption } from '@/components/Select';
import { useStaticDocumentTitle } from '@/hooks';
import { useBridge } from '@/hooks/useBridge';
import { useKeepsFocus } from '@/hooks/useKeepsFocus';
import { displayNameOf, useProjectsList } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { SUPPORTED_LOCALES } from '@/i18n/languageMap';
import { buildRepeat, defaultRepeatDraft, isRepeatValid, repeatDraftFrom, type RepeatDraft } from '@/pages/ChatPage/ChatInput/ScheduleSendPopover/repeat';
import { formatAbsolute, formatRepeat, weekdayName } from '@/pages/ChatPage/ScheduledMessagesPanel/formatSchedule';
import { sessionToPath, withWorkingDir } from '@/router/routes';
import {
  isSameWorkingDir,
  MessageType,
  SCHEDULED_REPEAT_WEEKDAYS,
  ScheduledMessageKind,
  ScheduledRepeatFrequency,
  type ScheduledMessage,
  type ScheduledRepeatWeekday,
} from '@/shared';
import { openChatWithoutFolder } from '@/utils/openChatWithoutFolder';
import { Button } from '@/components/Button';

/** A scheduled message as stored, with the name a task was given. */
export type ScheduledTask = ScheduledMessage & { title?: string };

const QUERY_KEY = [MessageType.GET_ALL_SCHEDULED_MESSAGES];
const NO_FOLDER = '';
const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus';
const FIELD = 'w-full rounded-[8px] border border-border-control bg-surface-overlay px-2.5 py-1.5 text-sm text-text-primary outline-none transition-colors placeholder:text-text-tertiary hover:border-text-tertiary focus:border-border-focus';
/** A row's action: no frame of its own, so five of them read as one quiet line. */
const CHIP = `inline-flex h-[26px] items-center rounded-full bg-surface-sunken px-3 text-xs text-text-primary transition-colors hover:bg-surface-hover ${FOCUS}`;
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

/** What the form holds. */
interface TaskDraft {
  name: string;
  prompt: string;
  example?: Example;
  folder?: string;
  mode: Mode;
  repeat: RepeatDraft;
}

/** What the user changed in a form. The parts of the schedule count one by one. */
type TaskChanges = Partial<Omit<TaskDraft, 'repeat'>> & { repeat?: Partial<RepeatDraft> };

/**
 * Forms the user changed and has not saved or cancelled, by the id of the task or `NEW`: a page left
 * with one open (a chat opened from the rail, the palette) has it open again on return. A task's form
 * keeps only what the user changed: the rest may be changed in the task's own chat meanwhile. In this
 * window only, never on disk.
 */
const drafts = new Map<string, TaskChanges>();
const NEW = 'new';

/** For tests: no form was left open. */
export function resetTaskDrafts(): void {
  drafts.clear();
}

/** The fields of [to] that are not as in [from]. */
function differing<T extends object>(to: T, from: T): Partial<T> {
  return Object.fromEntries(Object.entries(to).filter(([field, value]) => value !== from[field as keyof T])) as Partial<T>;
}

/** What [draft] changes in [from]. */
function changesIn(draft: TaskDraft, from: TaskDraft): TaskChanges {
  const repeat = differing(draft.repeat, from.repeat);
  return { ...differing({ ...draft, repeat: from.repeat }, from), ...(Object.keys(repeat).length > 0 && { repeat }) };
}

/** [from] with [changes] made in it. */
function withChanges(from: TaskDraft, changes: TaskChanges): TaskDraft {
  return { ...from, ...changes, repeat: { ...from.repeat, ...changes.repeat } };
}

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
  const { confirm, confirmDialog } = useConfirmDialog();
  // The task as it is now: its own chat may change it while this form is open or kept.
  const untouched: TaskDraft = {
    name: task?.title ?? (example ? t(`examples.${example}.name`) : ''),
    prompt: task?.message ?? (example ? t(`examples.${example}.prompt`) : ''),
    example,
    folder: undefined,
    mode: MODES.includes(task?.inputMode as Mode) ? task!.inputMode as Mode : 'plan',
    repeat: task ? repeatDraftFrom(task) : { ...defaultRepeatDraft(), choice: ScheduledRepeatFrequency.WEEKDAYS },
  };
  const draftKey = task?.id ?? NEW;
  // Opened again by the page, not by the user: the caret stays where it is.
  const [kept] = useState(() => drafts.has(draftKey));
  const [changes, setChanges] = useState<TaskChanges>(() => drafts.get(draftKey) ?? {});
  // A field put back to what the task has is no change.
  const change = (part: TaskChanges) => (
    setChanges(before => changesIn(withChanges(withChanges(untouched, before), part), untouched))
  );
  const draft = withChanges(untouched, changes);
  const { name, prompt, example: selectedExample, folder: chosenFolder, mode, repeat } = draft;
  const activeDir = useWorkingDirOrNull()?.workingDirectory;
  const needsProject = !task && selectedExample === 'dailyChanges';
  const current = activeDir && projects.find(project => isSameWorkingDir(project.path, activeDir));
  const folder = chosenFolder ?? (needsProject && current ? current.path : NO_FOLDER);
  const missingProject = needsProject && !folder;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  // The form may be drawn once more between the end of it and its going away.
  const finished = useRef(false);
  useEffect(() => {
    if (finished.current) return;
    if (Object.keys(changes).length === 0) drafts.delete(draftKey);
    // A folder only suggested so far is kept as shown: the window may be in another project on return.
    else drafts.set(draftKey, task ? changes : { ...draft, folder: chosenFolder ?? (folder || undefined) });
  });
  /** Saved or cancelled: there is nothing to come back to. */
  const done = () => {
    finished.current = true;
    drafts.delete(draftKey);
    onDone();
  };

  const folders = useMemo<SelectOption[]>(() => [
    { value: NO_FOLDER, label: t('form.noFolder'), italic: true },
    ...projects.map(project => ({ value: project.path, label: `${displayNameOf(project, projectMeta)} · ${project.path}` })),
    // The folder of a kept form may have left the list since, and the task still runs there.
    ...(folder && !projects.some(project => project.path === folder) ? [{ value: folder, label: `${folderName(folder)} · ${folder}` }] : []),
  ], [projects, projectMeta, folder, t]);
  /** Text of the user's own, not one of the examples', in whichever language the app was when it filled the form. */
  const isOwn = (text: string, part: 'name' | 'prompt') => (
    text.trim() !== '' && !EXAMPLES.some(id => SUPPORTED_LOCALES.some(lng => text === t(`examples.${id}.${part}`, { lng })))
  );
  const fill = async (chosen: Example) => {
    if (isOwn(name, 'name') || isOwn(prompt, 'prompt')) {
      const sure = await confirm({
        title: t('examples.replace.title'),
        message: t('examples.replace.message'),
        confirmLabel: t('examples.replace.confirm'),
        variant: 'danger',
      });
      if (!sure) return;
    }
    change({ example: chosen, name: t(`examples.${chosen}.name`), prompt: t(`examples.${chosen}.prompt`) });
  };
  const valid = !missingProject && prompt.trim() !== '' && isRepeatValid(repeat) && repeat.choice !== 'none';

  const create = async (event: FormEvent) => {
    event.preventDefault();
    if (!valid || busy) return;
    setBusy(true);
    setError('');
    try {
      if (task) {
        // Only what was changed here; the core leaves the rest as it is by now.
        await send(MessageType.UPDATE_SCHEDULED_MESSAGE, {
          sessionId: task.sessionId,
          id: task.id,
          ...('prompt' in changes && { message: prompt.trim() }),
          // An emptied name takes the name away.
          ...('name' in changes && { title: name.trim() || null }),
          ...('repeat' in changes && { repeat: buildRepeat(repeat) }),
          // A mode the form does not offer is shown as the safest one, so that is what is saved.
          ...(('mode' in changes || !MODES.includes(task.inputMode as Mode)) && { inputMode: mode }),
        });
        await client.invalidateQueries({ queryKey: QUERY_KEY });
        done();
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
      done();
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
            <button key={id} type="button" className={CHIP} onClick={() => void fill(id)}>{t(`examples.${id}.name`)}</button>
          ))}
        </div>
      )}
      <label className="block space-y-1.5">
        <span className={LABEL}>{t('form.name')}</span>
        <input autoFocus={!kept} value={name} onChange={event => change({ name: event.target.value })} maxLength={200} className={FIELD} />
      </label>
      <label className="block space-y-1.5">
        <span className={LABEL}>{t('form.prompt')}</span>
        <textarea value={prompt} onChange={event => change({ prompt: event.target.value })} rows={5} className={FIELD} />
      </label>
      <div className="flex flex-wrap items-end gap-3">
        <div className="space-y-1.5">
          <span className={LABEL}>{t('form.repeat')}</span>
          <Select
            value={repeat.choice}
            options={FREQUENCIES.map(frequency => ({ value: frequency, label: tp(`scheduleSend.repeat.${frequency}`) }))}
            onChange={value => change({ repeat: { choice: value as ScheduledRepeatFrequency } })}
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
              onChange={value => change({ repeat: { weekday: value as ScheduledRepeatWeekday } })}
              ariaLabel={t('form.weekday')}
              className={`${FIELD} min-w-[140px] text-start`}
            />
          </div>
        )}
        {repeat.choice === ScheduledRepeatFrequency.HOURLY ? (
          <label className="space-y-1.5">
            <span className={LABEL}>{t('form.minute')}</span>
            <input type="number" min={0} max={59} value={repeat.minute} onChange={event => change({ repeat: { minute: Number(event.target.value) } })} className={`${FIELD} w-24`} />
          </label>
        ) : (
          <label className="space-y-1.5">
            <span className={LABEL}>{t('form.time')}</span>
            <input type="time" value={repeat.time} onChange={event => change({ repeat: { time: event.target.value } })} className={`${FIELD} w-32`} />
          </label>
        )}
        <span className="pb-2 text-xs text-text-tertiary">{repeat.timeZone}</span>
      </div>
      <div className="flex flex-wrap items-end gap-3">
        <div className="min-w-[240px] flex-1 space-y-1.5">
          <span className={LABEL}>{t('form.folder')}</span>
          {task
            ? <p className="break-all py-1.5 text-sm text-text-secondary" title={t('form.folderFixed')}>{task.workingDir ?? '—'}</p>
            : <Select value={folder} options={folders} onChange={value => change({ folder: value })} ariaLabel={t('form.folder')} className={`${FIELD} text-start`} />}
          {missingProject && <p role="status" className="text-xs text-state-warning-fg">{t('chooseProject')}</p>}
        </div>
        <div className="space-y-1.5">
          <span className={LABEL}>{t('form.mode')}</span>
          <Select
            value={mode}
            options={MODES.map(each => ({ value: each, label: t(`form.modes.${each}`) }))}
            onChange={value => change({ mode: value as Mode })}
            ariaLabel={t('form.mode')}
            className={`${FIELD} min-w-[200px] text-start`}
          />
        </div>
      </div>
      {error && <p role="alert" className="whitespace-pre-wrap text-sm text-state-error-fg">{error}</p>}
      <div className="flex justify-end gap-2 border-t border-border-subtle pt-4">
        <Button variant="quiet" size="lg" onClick={done}>{t('form.cancel')}</Button>
        <Button variant="primary" size="lg" type="submit" disabled={!valid || busy}>{task ? t('form.save') : t('form.create')}</Button>
      </div>
      {confirmDialog}
    </form>
  );
}

function TaskRow({ task }: { task: ScheduledTask }) {
  const { t, i18n } = useTranslation('tasks');
  const { t: tc } = useTranslation('chat');
  const { send } = useBridge();
  const client = useQueryClient();
  const navigate = useNavigate();
  const scheduled = useScheduledMessagesOrNull();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [editing, setEditing] = useState(() => drafts.has(task.id));
  const editButton = useRef<HTMLButtonElement>(null);
  const runButton = useRef<HTMLButtonElement>(null);
  const pauseButton = useRef<HTMLButtonElement>(null);
  useKeepsFocus(runButton, busy);
  useKeepsFocus(pauseButton, busy);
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
  // A repeating task may have no chat before its first run, which makes it. A message scheduled once
  // was written in a chat, so its chat is always there.
  const hasChat = Boolean(task.lastRunAt) || !task.repeat;
  const openChat = () => {
    if (!task.repeat) scheduled?.openPanelIn(task.sessionId);
    navigate(withWorkingDir(sessionToPath(task.sessionId), task.workingDir));
  };
  if (editing) {
    const close = () => {
      setEditing(false);
      window.setTimeout(() => editButton.current?.focus(), 0);
    };
    return <li data-task={task.id}><TaskForm task={task} onDone={close} /></li>;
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
          <Button ref={runButton} variant="quiet" disabled={busy} onClick={() => void act(MessageType.RUN_SCHEDULED_MESSAGE, {}, 120_000)}>
            <PlayIcon className={ICON} aria-hidden="true" />{t('row.runNow')}
          </Button>
          {task.repeat && (
            <Button ref={pauseButton} variant="quiet" disabled={busy} onClick={() => void act(MessageType.UPDATE_SCHEDULED_MESSAGE, { paused: !task.paused })}>
              {task.paused ? <PlayIcon className={ICON} aria-hidden="true" /> : <PauseIcon className={ICON} aria-hidden="true" />}
              {task.paused ? t('row.resume') : t('row.pause')}
            </Button>
          )}
          {/* A message scheduled once is edited in its own chat: "Open its chat" opens that chat's list. */}
          {task.repeat && (
            <Button ref={editButton} variant="quiet" disabled={busy} onClick={() => setEditing(true)}>
              <PencilSquareIcon className={ICON} aria-hidden="true" />{t('row.edit')}
            </Button>
          )}
          {hasChat && task.workingDir && (
            <Button variant="quiet" onClick={openChat}>
              <ChatBubbleLeftRightIcon className={ICON} aria-hidden="true" />{t('row.open')}
            </Button>
          )}
          <Button variant="quiet" className="ms-auto" disabled={busy} onClick={() => void remove()}>
            <TrashIcon className={ICON} aria-hidden="true" />{t('row.delete')}
          </Button>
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
  const { send, isConnected } = useBridge();
  // The form, opened empty (true) or filled from an example.
  const [adding, setAdding] = useState<false | true | Example>(() => drafts.has(NEW));
  const query = useQuery({
    queryKey: QUERY_KEY,
    enabled: isConnected,
    // A run changes a task's next time and last status, and its chat may change the task itself. The
    // page is not told, so it asks: when it opens, over the list it remembers, and while it is open.
    refetchOnMount: 'always',
    refetchInterval: 30_000,
    queryFn: () => send<{ schedules: Record<string, ScheduledTask[]> }>(MessageType.GET_ALL_SCHEDULED_MESSAGES, {}),
  });
  const tasks = useMemo(() => tasksOf(query.data?.schedules), [query.data]);
  // With no task yet, the way to make one is in the empty state itself, next to an example.
  const empty = Boolean(query.data) && tasks.length === 0;

  // The form closes, or a task is deleted, and the focused button goes with it: the keyboard goes on
  // at New task instead of the top of the page.
  const newButton = useRef<HTMLButtonElement>(null);
  const count = tasks.length;
  const before = useRef({ adding, count });
  useEffect(() => {
    const gone = (before.current.adding && !adding) || count < before.current.count;
    before.current = { adding, count };
    if (gone && document.activeElement === document.body) newButton.current?.focus();
  }, [adding, count]);

  return (
    <div className="scene-through flex h-full flex-col bg-surface-base">
      <PageHeader back title={t('title')} />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto w-full max-w-3xl space-y-5 px-5 py-6">
          <div className="flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
            <p className="min-w-[240px] max-w-[60ch] flex-1 text-sm leading-relaxed text-text-secondary">{t('intro')}</p>
            {!adding && !empty && (
              <Button ref={newButton} variant="primary" size="lg" onClick={() => setAdding(true)}>
                <PlusIcon className="h-4 w-4" strokeWidth={2} aria-hidden="true" />{t('new')}
              </Button>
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
                <Button ref={newButton} variant="primary" size="lg" onClick={() => setAdding(true)}>
                  <PlusIcon className="h-4 w-4" strokeWidth={2} aria-hidden="true" />{t('new')}
                </Button>
                <Button variant="line" size="lg" onClick={() => setAdding('dailyChanges')}>
                  {t('useExample')}
                </Button>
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
