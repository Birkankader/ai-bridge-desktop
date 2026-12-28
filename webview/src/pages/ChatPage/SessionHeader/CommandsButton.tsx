import { useEffect, useRef, useState } from 'react';
import toast from 'react-hot-toast';
import { CheckIcon, ChevronDownIcon, PlayIcon, PlusIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { RailMenu, type RailMenuEntry } from '@/components/AppShell/RailMenu';
import { RailStatusMark } from '@/components/AppShell/RailStatusMark';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { noticeRuns, runCommand, runOf, useTerminals, type CommandRun } from '../panels/terminalStore';
import { CommandsDialog } from './CommandsDialog';
import { PASSED_SHOWN_MS, shownRun, suggested, type ProjectCommandsAnswer } from './projectCommands';

const ICON = 'h-3.5 w-3.5 shrink-0';

/**
 * The project's commands, one click away: the user's own, then what the project's build files
 * suggest. A command runs in the terminal panel, in the user's own shell, only when it is clicked;
 * the button says that it runs and how it ended.
 */
export function CommandsButton({ workingDir, compact }: { workingDir: string; compact: boolean }) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const terminals = useTerminals();
  const trigger = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; align: 'start' | 'end'; answer: ProjectCommandsAnswer } | null>(null);
  const [editing, setEditing] = useState(false);
  const loading = useRef(false);

  // A good end leaves the button by itself after a while.
  const [now, setNow] = useState(() => Date.now());
  const shown = shownRun(terminals, workingDir, now);
  const passed = shown?.outcome === 'passed';
  useEffect(() => { setNow(Date.now()); }, [terminals]);
  useEffect(() => {
    if (!passed) return;
    const timer = window.setTimeout(() => setNow(Date.now()), PASSED_SHOWN_MS);
    return () => window.clearTimeout(timer);
  }, [passed, terminals]);

  const openMenu = async () => {
    if (menu) {
      setMenu(null);
      return;
    }
    if (loading.current) return;
    loading.current = true;
    try {
      const answer = await send<ProjectCommandsAnswer>(MessageType.GET_PROJECT_COMMANDS, { workingDir });
      const button = trigger.current;
      if (answer?.status !== 'ok') throw new Error(answer?.error);
      if (!button) return;
      const box = button.getBoundingClientRect();
      const rtl = getComputedStyle(button).direction === 'rtl';
      setMenu({ x: rtl ? box.left : box.right, y: box.bottom + 4, align: rtl ? 'start' : 'end', answer });
      noticeRuns(workingDir);
    } catch (error) {
      console.warn('[CommandsButton] GET_PROJECT_COMMANDS failed', error);
      toast.error(t('commands.loadFailed'));
    } finally {
      loading.current = false;
    }
  };

  const start = (run: CommandRun) => { void runCommand(send, workingDir, run, t('terminal.openFailed')); };
  const iconOf = (command: string) => {
    const last = runOf(terminals, workingDir, command);
    if (!last) return <PlayIcon className={ICON} />;
    if (last.exitCode === undefined) return <RailStatusMark status="running" />;
    return last.exitCode === 0
      ? <CheckIcon className={`${ICON} text-state-success-fg`} />
      : <XMarkIcon className={`${ICON} text-state-error-fg`} />;
  };
  const itemsOf = (answer: ProjectCommandsAnswer): RailMenuEntry[] => {
    const own = answer.commands ?? [];
    const found = suggested(answer);
    return [
      ...(own.length + found.length > 0
        ? [{ id: 'where', caption: t('commands.where') }]
        : [{ id: 'none', caption: t('commands.none') }]),
      ...own.map(({ id, name, command }) => ({
        id, label: name, code: command, icon: iconOf(command), onSelect: () => start({ name, command }),
      })),
      ...found.map(({ kind, command }) => ({
        id: `${kind}:${command}`,
        label: t(`commands.do.${kind}`),
        code: command,
        icon: iconOf(command),
        onSelect: () => start({ name: t(`commands.kind.${kind}`), command, test: kind === 'test' }),
      })),
      { id: 'line', separator: true },
      {
        id: 'edit',
        label: t(own.length > 0 ? 'commands.addOrDelete' : 'commands.add'),
        icon: <PlusIcon className={ICON} />,
        onSelect: () => setEditing(true),
      },
    ];
  };

  const words = shown
    ? t(`commands.${shown.run.test && shown.outcome !== 'running' ? `test_${shown.outcome}` : shown.outcome}`, { name: shown.run.name })
    : t('commands.title');
  return (
    <>
      <button
        ref={trigger}
        type="button"
        data-project-commands={shown?.outcome ?? ''}
        data-words
        aria-haspopup="menu"
        aria-expanded={menu !== null}
        aria-label={shown ? `${t('commands.title')}: ${words}` : words}
        title={shown ? `${words}\n${shown.run.command}` : t('commands.hint')}
        onClick={() => { void openMenu(); }}
        className="inline-flex h-7 max-w-[15rem] shrink-0 items-center gap-1.5 whitespace-nowrap rounded-[7px] border border-border-default px-2.5 text-label font-medium text-text-primary hover:bg-surface-hover"
      >
        {shown?.outcome === 'running' ? <RailStatusMark status="running" />
          : shown?.outcome === 'passed' ? <CheckIcon className={`${ICON} text-state-success-fg`} aria-hidden="true" />
          : shown?.outcome === 'failed' ? <XMarkIcon className={`${ICON} text-state-error-fg`} aria-hidden="true" />
          : <PlayIcon className={ICON} aria-hidden="true" />}
        {!compact && <span className="min-w-0 truncate">{words}</span>}
        <ChevronDownIcon className="h-3 w-3 shrink-0 text-text-secondary" aria-hidden="true" />
      </button>
      <span role="status" className="sr-only">{shown ? words : ''}</span>
      {menu && (
        <RailMenu
          x={menu.x}
          y={menu.y}
          align={menu.align}
          label={t('commands.title')}
          trigger={trigger}
          onClose={() => setMenu(null)}
          items={itemsOf(menu.answer)}
        />
      )}
      {editing && <CommandsDialog workingDir={workingDir} onClose={() => setEditing(false)} />}
    </>
  );
}
