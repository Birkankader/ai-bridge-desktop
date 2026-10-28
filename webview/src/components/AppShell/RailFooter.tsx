import type { ReactNode } from 'react';
import { useLocation } from 'react-router-dom';
import { Cog6ToothIcon } from '@heroicons/react/24/outline';
import { Route, pathToRoute } from '@/router/routes';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { useScheduledMessagesOrNull } from '@/contexts/ScheduledMessagesContext';
import { useWorkflowStateOrNull } from '@/contexts/WorkflowStateContext';
import { useTranslation } from '@/i18n';

interface FooterRowProps {
  icon: ReactNode;
  label: string;
  /** The quiet word at the far side: a time, a count. */
  meta?: string;
  onClick: () => void;
  disabled?: boolean;
}

function FooterRow({ icon, label, meta, onClick, disabled }: FooterRowProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      className="flex h-[32px] w-full items-center gap-[10px] rounded-lg px-2 text-start text-[1rem] hover:bg-surface-hover disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:bg-transparent focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
    >
      <span aria-hidden="true" className="grid shrink-0 text-text-secondary">{icon}</span>
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {meta && <span className="shrink-0 text-[0.923rem] text-text-secondary">{meta}</span>}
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

const ICON_PROPS = { width: 16, height: 16, viewBox: '0 0 16 16', fill: 'none', stroke: 'currentColor', strokeWidth: 1.4, 'aria-hidden': true } as const;

/**
 * The rows at the foot of the rail (board 2A): the things that belong to the
 * conversation or the app rather than to one chat. Each says what it has to
 * tell from data the window already holds: the next scheduled message and the
 * background tasks come from their contexts, so the rail asks for nothing new.
 * (The MCP servers' health is read by the settings page when it is opened; a
 * count here would run every server's check each time the rail is drawn.)
 *
 * Scheduled messages and background tasks open panels that belong to the
 * conversation, so they are available while one is on screen.
 */
export function RailFooter({ onNavigate }: { onNavigate: () => void }) {
  const { t, i18n } = useTranslation('shell');
  const location = useLocation();
  const scheduled = useScheduledMessagesOrNull();
  const workflow = useWorkflowStateOrNull();
  const route = pathToRoute(location.pathname);
  const inConversation = route === Route.NEW_SESSION || route === Route.SESSION;

  const nextScheduled = scheduled ? nextScheduledLabel(scheduled.reservations.map((r) => r.sendAt), i18n.language) : null;
  const running = workflow?.runningTasks.length ?? 0;
  const finished = workflow?.finishedTasks.length ?? 0;
  const tasksMeta = running > 0
    ? t('rail.tasksRunning', { count: running })
    : finished > 0
      ? t('rail.tasksDone', { count: finished })
      : undefined;

  return (
    <div className="flex flex-col gap-0.5 border-t border-border-default pt-2.5">
      {scheduled && (
        <FooterRow
          icon={<svg {...ICON_PROPS}><circle cx="8" cy="8" r="6" /><path d="M8 5v3.2l2 1.3" /></svg>}
          label={t('rail.scheduled')}
          meta={nextScheduled ?? undefined}
          disabled={!inConversation}
          onClick={() => { scheduled.openPanel(); onNavigate(); }}
        />
      )}
      {workflow && (
        <FooterRow
          icon={<svg {...ICON_PROPS} strokeLinejoin="round"><path d="M8 2 2 5l6 3 6-3-6-3zM2 8l6 3 6-3M2 11l6 3 6-3" /></svg>}
          label={t('rail.backgroundTasks')}
          meta={tasksMeta}
          disabled={!inConversation}
          onClick={() => { workflow.openPanel(); onNavigate(); }}
        />
      )}
      <FooterRow
        icon={<svg {...ICON_PROPS} strokeLinecap="round"><path d="M6 2v3M10 2v3M4.5 5h7v2.5a3.5 3.5 0 0 1-7 0V5zM8 11v3" /></svg>}
        label={t('rail.mcpServers')}
        onClick={() => { void openSettingsAt(Route.SETTINGS_MCP); onNavigate(); }}
      />
      <FooterRow
        icon={<Cog6ToothIcon width={16} height={16} />}
        label={t('rail.settings')}
        onClick={() => { void openSettingsAt(Route.SETTINGS_GENERAL); onNavigate(); }}
      />
    </div>
  );
}
