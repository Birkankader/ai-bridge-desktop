import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import {
  ArrowPathIcon,
  PauseIcon,
  PencilSquareIcon,
  PlayCircleIcon,
  PlayIcon,
  TrashIcon,
  XMarkIcon,
} from '@heroicons/react/24/outline';
import { Portal } from '@/components/Portal';
import { useChatInputFocus } from '@/contexts/ChatInputFocusContext';
import { useScheduledMessages } from '@/contexts/ScheduledMessagesContext';
import {
  SCHEDULED_PAUSED_AFTER_FAILURES,
  SCHEDULED_PAUSED_NO_NEXT_RUN,
  ScheduledMessageKind,
  type ScheduledMessage,
} from '@/shared';
import { useTranslation } from '@/i18n';
import { ScheduleSendPopover } from '../ChatInput/ScheduleSendPopover';
import { formatAbsolute, formatRepeat, isolateLtr, localTimeZone, relativeParts } from './formatSchedule';
import { useNow } from '@/hooks/useNow';
import { useEscapeLayer } from '@/components/escapeLayer';

function ReservationRow({ reservation, now }: { reservation: ScheduledMessage; now: number }) {
  const { t, i18n } = useTranslation('chat');
  const { cancel, startEdit, runNow, setPaused } = useScheduledMessages();
  // Auto-resume reservations are managed by the limit banner, not hand-editable;
  // still listed (read-only) so the user sees everything pending on the session.
  const isAutoResume = reservation.kind === ScheduledMessageKind.AUTO_RESUME;
  // A message the user scheduled can be sent now; one that repeats can also be paused.
  const isUserScheduled = reservation.kind === ScheduledMessageKind.USER_SCHEDULED;
  const repeat = reservation.repeat;
  const paused = repeat !== undefined && reservation.paused === true;
  // Toggle between the 3-line clamp and the full message.
  const [expanded, setExpanded] = useState(false);
  const localZone = localTimeZone();

  // Live "in N …" label (top-right), recomputed each second via `now`.
  const rel = relativeParts(Date.parse(reservation.sendAt), now);
  const relativeLabel = paused
    ? null
    : rel.unit === 'now'
      ? t('scheduledMessages.relative.soon')
      : t(`scheduledMessages.relative.${rel.unit}`, { count: rel.count });

  return (
    <div className="rounded-lg border border-border-subtle bg-surface-base px-3 py-2.5">
      <div className="flex items-start gap-2">
        {/* Message — click to toggle full text / 3-line clamp. */}
        <button
          type="button"
          onClick={() => setExpanded((v) => !v)}
          className={`min-w-0 flex-1 text-start text-text-primary text-label break-words whitespace-pre-wrap ${
            expanded ? '' : 'line-clamp-3'
          }`}
        >
          {reservation.message}
        </button>
        {/* Live relative time, top-right. */}
        {paused ? (
          <span className="shrink-0 mt-0.5 rounded-full bg-surface-hover px-2 py-0.5 text-2xs font-medium text-state-warning-fg">
            {t('scheduledMessages.paused')}
          </span>
        ) : (
          <span className="shrink-0 text-2xs text-text-tertiary tabular-nums mt-0.5">
            {relativeLabel}
          </span>
        )}
      </div>
      {repeat && (
        <div className="mt-1 flex items-center gap-1.5 text-2xs text-text-secondary">
          <ArrowPathIcon className="w-3.5 h-3.5 shrink-0" />
          <span className="min-w-0 break-words">{formatRepeat(repeat, t, i18n?.language)}</span>
        </div>
      )}
      {repeat && reservation.lastRunAt && reservation.lastStatus && (
        <div className="mt-0.5 text-2xs text-text-tertiary">
          {t('scheduledMessages.lastRun', {
            when: isolateLtr(formatAbsolute(reservation.lastRunAt)),
            status: t(`scheduledMessages.status.${reservation.lastStatus}`),
          })}
        </div>
      )}
      {paused && reservation.pausedReason === SCHEDULED_PAUSED_AFTER_FAILURES && (
        <div className="mt-0.5 text-2xs text-state-error-fg">
          {t('scheduledMessages.pausedAfterFailures', {
            count: reservation.consecutiveFailures ?? 0,
          })}
        </div>
      )}
      {paused && reservation.pausedReason === SCHEDULED_PAUSED_NO_NEXT_RUN && (
        <div className="mt-0.5 text-2xs text-state-error-fg">
          {t('scheduledMessages.pausedNoNextRun')}
        </div>
      )}
      <div className="mt-1.5 flex items-center justify-between gap-2">
        {/* A paused message has no next run: the time it holds is the one it would have had. The times
            are the computer's, so a schedule kept in another zone says which zone that is. */}
        <span dir="ltr" className="text-caption text-text-tertiary tabular-nums">
          {paused ? '' : formatAbsolute(reservation.sendAt)}
          {!paused && repeat && localZone && repeat.timeZone !== localZone ? ` · ${localZone}` : ''}
        </span>
        <div className="flex items-center gap-1 shrink-0">
          {isUserScheduled && (
            <button
              onClick={() => runNow(reservation.id)}
              className="p-1 rounded text-text-secondary transition-colors hover:bg-surface-hover hover:text-text-primary"
              title={t('scheduledMessages.runNow')}
              aria-label={t('scheduledMessages.runNow')}
            >
              <PlayIcon className="w-4 h-4" />
            </button>
          )}
          {isUserScheduled && repeat && (
            <button
              onClick={() => setPaused(reservation.id, !paused)}
              className="p-1 rounded text-text-secondary transition-colors hover:bg-surface-hover hover:text-text-primary"
              title={t(paused ? 'scheduledMessages.resume' : 'scheduledMessages.pause')}
              aria-label={t(paused ? 'scheduledMessages.resume' : 'scheduledMessages.pause')}
            >
              {paused ? <PlayCircleIcon className="w-4 h-4" /> : <PauseIcon className="w-4 h-4" />}
            </button>
          )}
          {!isAutoResume && (
            <button
              onClick={() => startEdit(reservation)}
              className="p-1 rounded text-text-secondary transition-colors hover:bg-surface-hover hover:text-text-primary"
              title={t('scheduledMessages.edit')}
            >
              <PencilSquareIcon className="w-4 h-4" />
            </button>
          )}
          <button
            onClick={() => cancel(reservation.id)}
            className="p-1 rounded text-text-secondary transition-colors hover:bg-surface-hover hover:text-state-error-fg"
            title={t('scheduledMessages.cancel')}
          >
            <TrashIcon className="w-4 h-4" />
          </button>
        </div>
      </div>
    </div>
  );
}

/**
 * Slide-in panel listing the current session's scheduled messages (reservations).
 * Mirrors BackgroundTasksPanel's shell; each row offers Edit (opens the
 * ScheduleSendPopover in edit mode via the context's editing state) and Cancel.
 */
export function ScheduledMessagesPanel() {
  const { t } = useTranslation('chat');
  const { reservations, panelOpen, closePanel } = useScheduledMessages();
  const { takeKeyboard } = useChatInputFocus();
  const panelRef = useRef<HTMLDivElement>(null);
  // Tick once a second while the panel is open so the relative labels stay live.
  const now = useNow(panelOpen);
  useEscapeLayer(panelOpen, true);

  // Move focus into the panel on open so Escape acts on it; restore on close. A panel that opened
  // together with its chat found the focus nowhere, so it goes where it does on arrival at any chat:
  // to a card that waits, else to the message box.
  useEffect(() => {
    if (!panelOpen) return;
    const prevFocus = document.activeElement as HTMLElement | null;
    panelRef.current?.focus();
    return () => {
      if (prevFocus && prevFocus !== document.body && prevFocus.isConnected) prevFocus.focus();
      else takeKeyboard();
    };
  }, [panelOpen, takeKeyboard]);

  // A row that goes away (Run now of a one-off message, Cancel) takes the focused button with it: focus
  // goes back to the panel instead of the page, so the keyboard user does not start from the top.
  const count = reservations.length;
  const lastCount = useRef(count);
  useEffect(() => {
    if (panelOpen && count < lastCount.current) {
      const active = document.activeElement;
      if (!active || active === document.body) panelRef.current?.focus();
    }
    lastCount.current = count;
  }, [count, panelOpen]);

  // Soonest send time first, paused ones last (a display-only sort — the original list is untouched).
  const sorted = [...reservations].sort(
    (a, b) =>
      Number(a.paused === true) - Number(b.paused === true) ||
      Date.parse(a.sendAt) - Date.parse(b.sendAt),
  );

  if (!panelOpen) return null;

  return (
    <Portal>
      <div
        ref={panelRef}
        role="region"
        aria-label={t('scheduledMessages.title')}
        tabIndex={-1}
        data-escape-layer="scheduled-messages"
        data-escape-beside
        onKeyDown={(e) => {
          if (e.key === 'Escape') {
            e.stopPropagation();
            closePanel();
          }
        }}
        // Under the title bar: over it, the close button here would lie on the window's own.
        className="fixed end-0 top-[44px] bottom-0 w-[24rem] max-w-[92vw] z-40 flex flex-col bg-surface-raised border-s border-t border-border-default shadow-2xl outline-none"
      >
        <div className="flex items-center justify-between px-4 h-[44px] border-b border-border-subtle shrink-0">
          <div className="text-text-primary text-body font-semibold">
            {t('scheduledMessages.title')}
          </div>
          <button
            onClick={closePanel}
            className="p-1 rounded hover:bg-surface-hover transition-colors"
            title={t('scheduledMessages.close')}
          >
            <XMarkIcon className="w-5 h-5 text-text-secondary" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-3 space-y-2">
          {reservations.length === 0 ? (
            <div className="text-text-primary/50 text-label text-center mt-8">
              {t('scheduledMessages.empty')}
            </div>
          ) : (
            sorted.map((r) => <ReservationRow key={r.id} reservation={r} now={now} />)
          )}
        </div>
      </div>
    </Portal>
  );
}

/**
 * Edit overlay: when a reservation is selected for editing (from a panel row's
 * Edit button), render the ScheduleSendPopover in edit mode as a centered modal.
 * Mounted alongside the panel so editing works whether the panel is open or not.
 */
export function ScheduledMessageEditOverlay() {
  const { editing, stopEdit } = useScheduledMessages();
  const open = editing !== null;

  // The popover leaves giving the focus back to its caller: here to the row's Edit button. It is read
  // before the popover, which takes the focus in an effect of its own, is painted.
  useLayoutEffect(() => {
    if (!open) return;
    const opener = document.activeElement;
    return () => {
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
    };
  }, [open]);

  if (!editing) return null;

  return (
    <Portal>
      <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
        <div className="w-[36rem] max-w-full">
          <ScheduleSendPopover editReservation={editing} onClose={stopEdit} />
        </div>
      </div>
    </Portal>
  );
}
