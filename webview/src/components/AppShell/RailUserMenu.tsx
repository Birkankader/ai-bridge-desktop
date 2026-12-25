import { useRef, useState, type KeyboardEvent } from 'react';
import { shortcutLabel } from '@/shortcuts/registry';
import { useLocation } from 'react-router-dom';
import { BookOpenIcon, ChevronUpDownIcon, Cog6ToothIcon, MoonIcon, SparklesIcon, SunIcon } from '@heroicons/react/24/outline';
import { Route, pathToRoute } from '@/router/routes';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { openGuide } from '@/utils/openGuide';
import { useAppUpdateOrNull } from '@/contexts/AppUpdateContext';
import { useScheduledMessagesOrNull } from '@/contexts/ScheduledMessagesContext';
import { useWorkflowStateOrNull } from '@/contexts/WorkflowStateContext';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { useOpenChatTasks } from '@/pages/ChatPage/taskBoard/useOpenChatTasks';
import { projectInitials } from '@/pages/ProjectSelectorPage/projectBadge';
import { useTranslation } from '@/i18n';
import { RailMenu, type RailMenuEntry } from './RailMenu';
import { BugReportButton } from '../BugReport/BugReportButton';
import { openWhatsNew, useWhatsNew } from '../WhatsNew/whatsNewStore';
import { ICON_BUTTON_CLASS } from '@/components/Button';
import { useLedgerView } from '@/hooks/useLedgerView';
import { useTheme } from '@/hooks/useTheme';

/**
 * Day or night, one click from the foot of the rail: the Ledger view keeps the switch beside the
 * user, as its two themes are one design. It writes the same setting as Settings › Appearance.
 */
function LedgerThemeButton() {
  const { t } = useTranslation('shell');
  const { isDark, toggleTheme } = useTheme();
  const label = t(isDark ? 'rail.themeToLight' : 'rail.themeToDark');
  const Icon = isDark ? SunIcon : MoonIcon;
  return (
    <button
      type="button"
      data-ledger-theme
      className={`${ICON_BUTTON_CLASS} h-9 w-9 shrink-0 rounded-[10px]`}
      aria-label={label}
      title={label}
      onClick={toggleTheme}
    >
      <Icon width={18} height={18} aria-hidden="true" />
    </button>
  );
}

/**
 * When the next reservation fires, short: the time of day for today, the date
 * and time for another day. Null when nothing is waiting.
 */
export function nextScheduledLabel(sendAts: readonly string[], locale: string | undefined, now: number = Date.now()): string | null {
  const times = sendAts.map((value) => Date.parse(value)).filter((value) => Number.isFinite(value) && value >= now);
  if (times.length === 0) return null;
  const next = new Date(Math.min(...times));
  const sameDay = next.toDateString() === new Date(now).toDateString();
  const options: Intl.DateTimeFormatOptions = sameDay
    ? { hour: 'numeric', minute: '2-digit' }
    : { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' };
  try {
    return new Intl.DateTimeFormat(locale, options).format(next);
  } catch {
    return new Intl.DateTimeFormat(undefined, options).format(next);
  }
}

/**
 * The name the user menu shows: the operating system's login name, else the
 * name of the home folder (the last segment of `C:\Users\Ada` or `/home/ada`),
 * else null, and the caller falls back to a word of its own.
 */
export function userDisplayName(userName: string | null, homeDir: string | null): string | null {
  const login = userName?.trim();
  if (login) return login;
  const last = (homeDir ?? '').split(/[\\/]+/).filter(Boolean).pop();
  // A bare drive ("C:\") is no one's name.
  return last && !/^[A-Za-z]:$/.test(last) ? last : null;
}

const ICON_PROPS = { width: 16, height: 16, viewBox: '0 0 16 16', fill: 'none', stroke: 'currentColor', strokeWidth: 1.4, 'aria-hidden': true } as const;

const SCHEDULED_ICON = <svg {...ICON_PROPS}><circle cx="8" cy="8" r="6" /><path d="M8 5v3.2l2 1.3" /></svg>;
const TASKS_ICON = <svg {...ICON_PROPS} strokeLinejoin="round"><path d="M8 2 2 5l6 3 6-3-6-3zM2 8l6 3 6-3M2 11l6 3 6-3" /></svg>;

interface Props {
  /** The operating system's login name, when the backend sent one. */
  userName: string | null;
  /** The home folder, whose name stands in for a missing login name. */
  homeDir: string | null;
  /** An action was taken: the drawer on a narrow window closes. */
  onNavigate: () => void;
}

/**
 * The user menu at the foot of the rail (board 2A): one row that names the user
 * and opens, above itself, what belongs to the app (Settings, the guide, the
 * notes of this version while there are any) and, under a line, what belongs to
 * the chat on screen: its waiting scheduled messages and its tasks. A row is
 * drawn only where it can be used, so nothing in the menu is ever greyed out.
 *
 * The rows of the chat say what they have to tell from data the window already
 * holds (their contexts), so the rail asks for nothing new. Because they are
 * folded into a menu, a running background task is also shown on the avatar and
 * read out by the button, so closing the menu does not hide that something is
 * running.
 */
export function RailUserMenu({ userName, homeDir, onNavigate }: Props) {
  const { t, i18n } = useTranslation('shell');
  const location = useLocation();
  const ledger = useLedgerView();
  const scheduled = useScheduledMessagesOrNull();
  const workflow = useWorkflowStateOrNull();
  const native = useNativeTasks();
  const openTasks = useOpenChatTasks();
  const hasWhatsNew = useWhatsNew(useAppUpdateOrNull()?.currentVersion ?? null) !== null;
  const buttonRef = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; width: number } | null>(null);
  const route = pathToRoute(location.pathname);
  const inConversation = route === Route.NEW_SESSION || route === Route.SESSION;

  const name = userDisplayName(userName, homeDir) ?? t('rail.userMenu');
  const running = native?.isNative ? native.runningCount : workflow?.runningTasks.length ?? 0;
  const finished = native?.isNative ? (native.group?.tasks.length ?? 0) - native.runningCount : workflow?.finishedTasks.length ?? 0;
  const tasksMeta = running > 0
    ? t('rail.tasksRunning', { count: running })
    : finished > 0
      ? t('rail.tasksDone', { count: finished })
      : undefined;

  const openMenu = () => {
    const box = buttonRef.current?.getBoundingClientRect();
    setMenu({ x: box?.left ?? 0, y: box?.top ?? 0, width: box?.width ?? 0 });
  };
  // The arrows open it too, as on any menu button; the menu itself opens above
  // the button, so ArrowUp is the natural one. Enter and Space are the click.
  const onButtonKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
    event.preventDefault();
    if (!menu) openMenu();
  };

  const items: RailMenuEntry[] = [
    {
      id: 'settings',
      label: t('rail.settings'),
      icon: <Cog6ToothIcon width={16} height={16} />,
      onSelect: () => { void openSettingsAt(Route.SETTINGS_MODEL); },
    },
    {
      id: 'guide',
      label: t('rail.guide'),
      icon: <BookOpenIcon width={16} height={16} />,
      onSelect: () => { openGuide(); onNavigate(); },
    },
  ];
  if (hasWhatsNew) {
    items.push({
      id: 'whats-new',
      label: t('palette.whatsNew'),
      icon: <SparklesIcon width={16} height={16} />,
      onSelect: () => { openWhatsNew(); onNavigate(); },
    });
  }
  const chatItems: RailMenuEntry[] = [];
  if (inConversation && scheduled && scheduled.reservations.length > 0) {
    chatItems.push({
      id: 'scheduled',
      label: t('rail.scheduled'),
      icon: SCHEDULED_ICON,
      meta: nextScheduledLabel(scheduled.reservations.filter(({ paused }) => !paused).map(({ sendAt }) => sendAt), i18n.language) ?? undefined,
      onSelect: () => { scheduled.openPanel(); onNavigate(); },
    });
  }
  // A built-in chat's tasks are on its task board, any other's in the Background tasks panel; the
  // row has the name of what it opens.
  if (inConversation && openTasks) {
    chatItems.push({
      id: 'tasks',
      label: native?.isNative ? t('chat:taskBoard.title') : t('rail.backgroundTasks'),
      icon: TASKS_ICON,
      meta: tasksMeta,
      onSelect: () => { openTasks(); onNavigate(); },
    });
  }
  if (chatItems.length > 0) items.push({ id: 'separator', separator: true }, ...chatItems);

  return (
    <div className="flex items-center gap-1 border-t border-border-subtle pt-2">
      <button
        ref={buttonRef}
        type="button"
        onClick={() => (menu ? setMenu(null) : openMenu())}
        onKeyDown={onButtonKeyDown}
        aria-haspopup="menu"
        aria-expanded={menu !== null}
        className="flex h-[48px] min-w-0 flex-1 items-center gap-3 rounded-[10px] px-2 text-start hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
      >
        <span
          aria-hidden="true"
          className="relative grid h-8 w-8 shrink-0 place-items-center rounded-full bg-accent-primary-subtle text-label font-semibold leading-none text-accent-primary-hover"
        >
          {projectInitials(name)}
          {running > 0 && (
            <span
              data-testid="rail-user-running"
              className="absolute -end-0.5 -top-0.5 h-2.5 w-2.5 animate-pulse-subtle rounded-full border-2 border-surface-sunken bg-accent-primary"
            />
          )}
        </span>
        <span className="min-w-0 flex-1 truncate text-title font-medium">{name}</span>
        {running > 0 && <span className="sr-only"> {t('rail.tasksRunning', { count: running })}</span>}
        <ChevronUpDownIcon width={16} height={16} aria-hidden="true" className="shrink-0 text-text-secondary" />
      </button>
      <button
        type="button"
        className={ICON_BUTTON_CLASS}
        title={`${t('rail.settings')} (${shortcutLabel('open-settings')})`}
        aria-label={t('rail.settings')}
        // The rail turns into the settings' own list of pages, so a drawer stays open on it.
        onClick={() => { void openSettingsAt(Route.SETTINGS_MODEL); }}
      >
        <Cog6ToothIcon width={17} height={17} aria-hidden="true" />
      </button>
      {ledger && <LedgerThemeButton />}
      {/* Reporting a bug is one click from every page, not a row folded into the menu. */}
      <BugReportButton onOpen={onNavigate} />
      {menu && (
        <RailMenu
          x={menu.x}
          y={menu.y}
          minWidth={menu.width}
          placement="above"
          label={t('rail.userMenu')}
          items={items}
          trigger={buttonRef}
          onClose={() => setMenu(null)}
        />
      )}
    </div>
  );
}
