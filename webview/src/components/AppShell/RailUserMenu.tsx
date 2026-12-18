import { useRef, useState, type KeyboardEvent } from 'react';
import { shortcutLabel } from '@/shortcuts/registry';
import { useLocation } from 'react-router-dom';
import { BookOpenIcon, ChevronUpDownIcon, Cog6ToothIcon, MoonIcon, SparklesIcon, SunIcon } from '@heroicons/react/24/outline';
import { Route, pathToRoute } from '@/router/routes';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { openTeams } from '@/utils/openTeams';
import { openGuide } from '@/utils/openGuide';
import { useScheduledMessagesOrNull } from '@/contexts/ScheduledMessagesContext';
import { useWorkflowStateOrNull } from '@/contexts/WorkflowStateContext';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { projectInitials } from '@/pages/ProjectSelectorPage/projectBadge';
import { useTranslation } from '@/i18n';
import { RailMenu, type RailMenuEntry } from './RailMenu';
import { BugReportButton } from '../BugReport/BugReportButton';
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
const MCP_ICON = <svg {...ICON_PROPS} strokeLinecap="round"><path d="M6 2v3M10 2v3M4.5 5h7v2.5a3.5 3.5 0 0 1-7 0V5zM8 11v3" /></svg>;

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
 * and opens, above itself, the things that belong to the app or to the
 * conversation rather than to one chat: Settings, MCP servers, the agents and
 * skills, the guide, scheduled messages, background tasks. The first four open
 * with no project, so the project selector has them too. The board and the
 * Teams area are rows of the rail itself, under New chat (SessionRail).
 *
 * The scheduled messages and the background tasks say what they have to tell
 * from data the window already holds (their contexts), so the rail asks for
 * nothing new. (The MCP servers' health is read by the settings page when it is
 * opened; a count here would run every server's check each time the rail is
 * drawn.) They open panels that belong to the conversation, so they are
 * available while one is on screen. Because the rows are folded into a menu, a
 * running background task is also shown on the avatar and read out by the
 * button, so closing the menu does not hide that something is running.
 */
export function RailUserMenu({ userName, homeDir, onNavigate }: Props) {
  const { t, i18n } = useTranslation('shell');
  const location = useLocation();
  const ledger = useLedgerView();
  const scheduled = useScheduledMessagesOrNull();
  const workflow = useWorkflowStateOrNull();
  const native = useNativeTasks();
  const buttonRef = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; width: number } | null>(null);
  const route = pathToRoute(location.pathname);
  const inConversation = route === Route.NEW_SESSION || route === Route.SESSION;

  const name = userDisplayName(userName, homeDir) ?? t('rail.userMenu');
  const nextScheduled = scheduled ? nextScheduledLabel(scheduled.reservations.map((r) => r.sendAt), i18n.language) : null;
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
      onSelect: () => { void openSettingsAt(Route.SETTINGS_MODEL); onNavigate(); },
    },
    {
      id: 'mcp',
      label: t('rail.mcpServers'),
      icon: MCP_ICON,
      onSelect: () => { void openSettingsAt(Route.SETTINGS_MCP); onNavigate(); },
    },
    {
      // The Agents and Skills tabs of the Teams area, whose Teams tab is a row of
      // the rail: agents first, the skills a tab away. Global like settings.
      id: 'agents',
      label: t('rail.agentsAndSkills'),
      icon: <SparklesIcon width={16} height={16} />,
      onSelect: () => { openTeams({ tab: 'agents' }); onNavigate(); },
    },
    {
      // The guide is global too: what the app can do, with a way into each thing.
      id: 'guide',
      label: t('rail.guide'),
      icon: <BookOpenIcon width={16} height={16} />,
      onSelect: () => { openGuide(); onNavigate(); },
    },
  ];
  // These two belong to a conversation, so with no project open (or outside a
  // chat) they stay visible but disabled, and the tooltip says why: hiding them
  // would leave the menu different from the one the user knows.
  items.push({ id: 'separator', separator: true });
  const conversationHint = inConversation ? undefined : t('rail.needsConversation');
  items.push({
    id: 'scheduled',
    label: t('rail.scheduled'),
    icon: SCHEDULED_ICON,
    meta: nextScheduled ?? undefined,
    disabled: !inConversation || !scheduled,
    title: conversationHint,
    onSelect: () => { scheduled?.openPanel(); onNavigate(); },
  });
  items.push({
    id: 'tasks',
    label: t('rail.backgroundTasks'),
    icon: TASKS_ICON,
    meta: tasksMeta,
    disabled: !inConversation || !workflow,
    title: conversationHint,
    onSelect: () => { workflow?.openPanel(); onNavigate(); },
  });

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
        onClick={() => { void openSettingsAt(Route.SETTINGS_MODEL); onNavigate(); }}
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
