import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  MessageType,
  ScheduledMessageKind,
  AutoResumeStatusPhase,
  AccountSwitchPreflightOutcome,
  type AccountSwitchPreflightResult,
  type ScheduledMessage,
} from '@/shared';
import { LoadedMessageType, getTextContent, isLimitErrorMessage, type LoadedMessageDto } from '@/types';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useChatStreamContext, useChatStreamMessages } from '@/contexts/ChatStreamContext';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useAutoResumeOverride } from '@/contexts/AutoResumeOverrideContext';
import { useScheduledMessages } from '@/contexts/ScheduledMessagesContext';
import { useAccounts } from '@/hooks/queries/useAccounts';
import {
  SCHEDULED_DELIVERY_USER_EVENT,
  type ScheduledDeliveryUserDetail,
} from '@/hooks/useScheduledDelivery/scheduledDeliveryEvent';
import { notify } from '@/notifications';
import { NotificationKind, SOUND_OFF } from '@/notifications/types';
import toast from 'react-hot-toast';
import { i18n } from '@/i18n';
import {
  AUTO_RESUME_MESSAGE,
  computeSendAt,
  computeCountdownSeconds,
  resolveAutoResumeStatusKey,
  parseResetsAtFromText,
  findNextAccountPoolAccount,
  type AutoResumeStatusView,
} from './autoResumeMath';

const ACCOUNT_SWITCH_PREFLIGHT_REQUEST_TIMEOUT_MS = 70_000;

/** The active usage-limit notice, derived from the session's messages. */
export interface LimitState {
  /** uuid of the assistant message that carries the limit notice. */
  messageUuid: string;
  /** ISO 8601 quota reset time parsed from the notice text, or null. */
  resetsAt: string | null;
  /** The human-readable limit phrase from the CLI message. */
  message: string;
}

/** Which single action button the banner should offer (mutually exclusive). */
export type AutoResumeAction = 'schedule' | 'cancel' | 'resumeNow';

export interface UseAutoResumeResult {
  /**
   * The effective `autoResumeOnLimit` preference. When on, the hook presses
   * `action` for the user; it never unlocks behavior the manual buttons lack.
   */
  autoResumeEnabled: boolean;
  /** The active limit notice, or null when none is showing. */
  limit: LimitState | null;
  /** The AUTO_RESUME reservation for this session, or null when unscheduled. */
  scheduled: ScheduledMessage | null;
  /** i18n key (relative to the `chat` namespace) for the live status line, or null. */
  statusKey: string | null;
  /** i18n key for account-pool switching status, or null when no pool switch is active. */
  accountPoolStatusKey: string | null;
  /** Whole seconds elapsed while the isolated account-switch preflight is running. */
  accountPoolElapsedSeconds: number | null;
  /** Non-limit failure that stopped the account-switch preflight early. */
  accountPoolError: string | null;
  /** Seconds left in the post-reset countdown (30…0), or null when not counting. */
  countdownSeconds: number | null;
  /** The button to show, or null when the banner should not render. */
  action: AutoResumeAction | null;
  /** Schedule an auto-resume reservation (sendAt = resetsAt + 30s). */
  schedule: () => void;
  /** Cancel the pending reservation. */
  cancel: () => void;
  /** Send "continue" immediately via the normal chat path (session is alive). */
  resumeNow: () => void;
}

/**
 * The active limit notice for a session, derived from its messages. Scanning
 * from the end: the newest limit assistant message with NO later user message is
 * "active" (a user message after it means the user typed again → auto-cancel,
 * spec 4). Because it reads the persisted message list — not a live
 * LIMIT_REACHED event — the banner survives session re-entry and reloads.
 */
function deriveLimit(messages: LoadedMessageDto[]): LimitState | null {
  for (let i = messages.length - 1; i >= 0; i--) {
    const m = messages[i];
    if (m.type === LoadedMessageType.User) return null;
    if (m.type === LoadedMessageType.Assistant && !m.isStreaming && m.uuid) {
      const text = getTextContent(m);
      if (isLimitErrorMessage(m)) {
        // Anchor the wall-clock reset ("resets 2:40am") to WHEN the limit message
        // arrived, not "now". Otherwise the parser keeps rolling a past time
        // forward to the next day, so a reset that already happened still reads
        // as a future time → wrong "schedule" instead of "resume now".
        const anchorMs = m.timestamp ? Date.parse(m.timestamp) : NaN;
        const anchor = Number.isNaN(anchorMs) ? new Date() : new Date(anchorMs);
        return { messageUuid: m.uuid, resetsAt: parseResetsAtFromText(text, anchor), message: text };
      }
    }
  }
  return null;
}

/**
 * Session-scoped state + actions for "auto-resume on usage-limit reset" (layer 2
 * webview). The limit notice is derived from the session's MESSAGES (not a live
 * event) so it persists across re-entry.
 *
 * ONE feature, one state machine. `action` is the single source of truth for
 * what may happen next on a limit notice — schedule (reset still ahead) → cancel
 * (reservation pending) → resumeNow (reset already passed). The banner renders
 * that action as a button; the `autoResumeOnLimit` preference presses the very
 * same action on the user's behalf. Auto-resume is therefore the FIRST STEP of
 * the manual flow being automated, never a parallel code path with its own
 * conditions — which is what makes the post-schedule UI and behavior identical
 * whether the reservation was booked by hand or automatically.
 */
export function useAutoResume(): UseAutoResumeResult {
  const { send, subscribe } = useBridgeContext();
  const { currentSessionId, inputMode, workingDirectory } = useSessionContext();
  const { sendMessage } = useChatStreamContext();
  const messages = useChatStreamMessages();
  const { settings, isLoading: settingsLoading } = useSettings();
  const { getOverride } = useAutoResumeOverride();
  const { accounts, accountPools, switchTo } = useAccounts();

  // Effective preference = session override ?? global default (app setting).
  // Modeled on Cursor's thinking/fast-mode: the global setting seeds each
  // session, but a session can flip it on the fly without touching the global.
  const globalDefault = settings[SettingKey.AUTO_RESUME_ON_LIMIT] ?? DEFAULT_SETTINGS[SettingKey.AUTO_RESUME_ON_LIMIT];
  const autoResumeEnabled = getOverride(currentSessionId) ?? globalDefault;

  // Reservations come from ScheduledMessagesContext — the SAME list the
  // "Scheduled messages" panel renders. Keeping a second private copy here (its own
  // GET_SCHEDULED_MESSAGES + SCHEDULED_MESSAGE_UPDATED subscription) let the
  // banner and the panel drift apart; one list means the reservation an
  // auto-resume creates is, by construction, the reservation the panel lists.
  const { reservations } = useScheduledMessages();
  const [status, setStatus] = useState<AutoResumeStatusView | null>(null);
  const [accountPoolStatusKey, setAccountPoolStatusKey] = useState<string | null>(null);
  const [accountPoolElapsedSeconds, setAccountPoolElapsedSeconds] = useState<number | null>(null);
  const [accountPoolError, setAccountPoolError] = useState<string | null>(null);
  const [nowMs, setNowMs] = useState<number>(() => Date.now());

  const scheduled = useMemo(
    () => reservations.find((s) => s.sessionId === currentSessionId && s.kind === ScheduledMessageKind.AUTO_RESUME) ?? null,
    [reservations, currentSessionId],
  );

  const [resolvedUuid, setResolvedUuid] = useState<string | null>(null);
  const rawLimit = useMemo(() => deriveLimit(messages), [messages]);
  const latestUserUuid = useMemo(() => {
    for (let i = messages.length - 1; i >= 0; i--) {
      if (messages[i].type === LoadedMessageType.User) return messages[i].uuid ?? null;
    }
    return null;
  }, [messages]);
  const deliveryUserRef = useRef<ScheduledDeliveryUserDetail | null>(null);
  const deliveryUser = deliveryUserRef.current;
  const lastLimitRef = useRef<{ sessionId: string | null; limit: LimitState } | null>(null);
  if (rawLimit) lastLimitRef.current = { sessionId: currentSessionId, limit: rawLimit };
  // PROCEEDING is emitted before delivery, not after admission. Keep the notice
  // through an optimistic user entry and a failed send until the scheduler ACK
  // removes the reservation; otherwise a failed send silently cancels itself.
  const deliveryLimit = scheduled &&
    (status?.phase === AutoResumeStatusPhase.PROCEEDING || status?.phase === AutoResumeStatusPhase.FAILED) &&
    deliveryUser?.sessionId === currentSessionId && deliveryUser.scheduleId === scheduled.id &&
    latestUserUuid === deliveryUser.userUuid &&
    lastLimitRef.current?.sessionId === currentSessionId
      ? lastLimitRef.current.limit : null;
  const activeLimit = rawLimit ?? deliveryLimit;
  const limit = activeLimit?.messageUuid === resolvedUuid ? null : activeLimit;

  // ── Reset status state when the active session changes ──────────────────────
  // The reservation list resets itself in ScheduledMessagesContext.
  useEffect(() => {
    setStatus(null);
    setAccountPoolStatusKey(null);
    setAccountPoolElapsedSeconds(null);
    setAccountPoolError(null);
    setResolvedUuid(null);
  }, [currentSessionId]);

  // ── Subscriptions (filtered to the current session) ─────────────────────────
  useEffect(() => {
    const onDeliveryUser = (event: Event) => {
      const detail = (event as CustomEvent<ScheduledDeliveryUserDetail>).detail;
      if (detail?.sessionId === currentSessionId && detail.scheduleId && detail.userUuid) {
        // The producer sends this synchronously after adding the optimistic row
        // and before IPC admission. A FAILED event in the same React batch is
        // therefore still tied to the exact scheduled row, never a manual send.
        deliveryUserRef.current = detail;
      }
    };
    window.addEventListener(SCHEDULED_DELIVERY_USER_EVENT, onDeliveryUser);
    return () => window.removeEventListener(SCHEDULED_DELIVERY_USER_EVENT, onDeliveryUser);
  }, [currentSessionId]);

  useEffect(() => {
    if (!currentSessionId) return;

    const unsubStatus = subscribe(MessageType.AUTO_RESUME_STATUS, (message) => {
      const p = message.payload as
        | { sessionId?: string; phase?: AutoResumeStatusView['phase']; error?: string; errorKind?: string }
        | undefined;
      if (!p || p.sessionId !== currentSessionId || !p.phase) return;
      setStatus({ phase: p.phase, error: p.error, errorKind: p.errorKind });
    });

    return unsubStatus;
  }, [currentSessionId, subscribe]);

  const rawLimitUuid = rawLimit?.messageUuid;
  const rawLimitReset = rawLimit?.resetsAt;
  useEffect(() => {
    if (rawLimitUuid) setStatus(null);
  }, [rawLimitUuid, rawLimitReset]);

  const autoActedForRef = useRef<string | null>(null);
  const canceledLimitRef = useRef<string | null>(null);
  const disabledSessionRef = useRef<string | null>(null);

  // ── Actions ─────────────────────────────────────────────────────────────────
  const schedule = useCallback(() => {
    if (!currentSessionId) return;
    const sendAt = computeSendAt(limit?.resetsAt);
    if (!sendAt) return;
    disabledSessionRef.current = null;
    canceledLimitRef.current = null;
    void send(MessageType.SCHEDULE_MESSAGE, {
      sessionId: currentSessionId,
      sendAt,
      message: AUTO_RESUME_MESSAGE,
      kind: ScheduledMessageKind.AUTO_RESUME,
    })
      .then(() => {
        toast.success(i18n.t('chat:autoResume.scheduledToast'));
      })
      .catch(() => {
        /* Backend failures are handled by the IPC interceptor. */
      });
  }, [currentSessionId, limit?.resetsAt, send]);

  const cancelReservation = useCallback(
    (notify: boolean) => {
      if (!currentSessionId || !scheduled) return;
      void send(MessageType.CANCEL_SCHEDULED_MESSAGE, {
        sessionId: currentSessionId,
        id: scheduled.id,
      })
        .then(() => {
          // Only the explicit "Undo" (cancel) button toasts; the silent auto-cancel
          // (user typed again after the limit) stays quiet.
          if (notify) toast(i18n.t('chat:autoResume.canceledToast'));
        })
        .catch(() => {
          /* best-effort */
        });
    },
    [currentSessionId, scheduled, send],
  );
  const cancel = useCallback(() => {
    canceledLimitRef.current = limit?.messageUuid ?? null;
    cancelReservation(true);
  }, [cancelReservation, limit?.messageUuid]);

  const previousPreferenceRef = useRef({ sessionId: currentSessionId, enabled: autoResumeEnabled });
  useEffect(() => {
    const previous = previousPreferenceRef.current;
    previousPreferenceRef.current = { sessionId: currentSessionId, enabled: autoResumeEnabled };
    if (previous.sessionId !== currentSessionId) {
      disabledSessionRef.current = null;
      autoActedForRef.current = null;
      canceledLimitRef.current = null;
    } else if (previous.enabled !== autoResumeEnabled) {
      autoActedForRef.current = null;
      canceledLimitRef.current = null;
      disabledSessionRef.current = autoResumeEnabled ? null : currentSessionId;
    }
    // Turning off cancels an already pending (or just acknowledged) automatic
    // reservation. A manual schedule remains usable with the default off.
    if (!autoResumeEnabled && currentSessionId && disabledSessionRef.current === currentSessionId && scheduled) {
      cancelReservation(false);
    }
  }, [currentSessionId, autoResumeEnabled, scheduled, cancelReservation]);

  const resumeNow = useCallback(() => {
    setStatus(null);
    sendMessage(AUTO_RESUME_MESSAGE, inputMode);
  }, [sendMessage, inputMode]);

  const accountPoolCandidate = useMemo(
    () => findNextAccountPoolAccount(accounts, accountPools),
    [accounts, accountPools],
  );
  const handledAccountPoolLimitRef = useRef<string | null>(null);
  useEffect(() => {
    if (!limit || !currentSessionId || !accountPoolCandidate || scheduled) return;
    if (handledAccountPoolLimitRef.current === limit.messageUuid) return;
    handledAccountPoolLimitRef.current = limit.messageUuid;
    setAccountPoolStatusKey('autoResume.accountPool.switching');
    setAccountPoolElapsedSeconds(0);
    setAccountPoolError(null);
    void switchTo(accountPoolCandidate.id)
      .then(() => send<AccountSwitchPreflightResult>(MessageType.VERIFY_ACCOUNT_SWITCH, {
        workingDir: workingDirectory ?? undefined,
        sessionId: currentSessionId,
      }, { timeout: ACCOUNT_SWITCH_PREFLIGHT_REQUEST_TIMEOUT_MS }))
      .then((result) => {
        if (result.outcome === AccountSwitchPreflightOutcome.SUCCESS) {
          setStatus(null);
          setAccountPoolStatusKey(null);
          setAccountPoolElapsedSeconds(null);
          setResolvedUuid(limit.messageUuid);
          sendMessage(buildAccountSwitchContinueReminder(), inputMode);
          return;
        }
        if (result.outcome === AccountSwitchPreflightOutcome.TIMEOUT) {
          setAccountPoolStatusKey('autoResume.accountPool.timedOut');
          setAccountPoolElapsedSeconds(null);
          return;
        }
        setAccountPoolStatusKey(null);
        setAccountPoolElapsedSeconds(null);
        setAccountPoolError(result.error ?? 'Account switch preflight failed');
      })
      .catch((error) => {
        setAccountPoolStatusKey(null);
        setAccountPoolElapsedSeconds(null);
        setAccountPoolError(error instanceof Error ? error.message : String(error));
      });
  }, [
    limit,
    currentSessionId,
    accountPoolCandidate,
    scheduled,
    switchTo,
    send,
    workingDirectory,
    sendMessage,
    inputMode,
  ]);

  useEffect(() => {
    if (accountPoolStatusKey !== 'autoResume.accountPool.switching') return;
    const startedAt = Date.now();
    const updateElapsed = () => setAccountPoolElapsedSeconds(Math.floor((Date.now() - startedAt) / 1000));
    updateElapsed();
    const id = window.setInterval(updateElapsed, 250);
    return () => window.clearInterval(id);
  }, [accountPoolStatusKey]);

  // ── Auto-cancel a reservation when the limit is no longer active ─────────────
  // deriveLimit already drops `limit` once the user types again; when that
  // happens with a reservation still pending, cancel it (spec 4).
  useEffect(() => {
    if (!limit && scheduled && messages.some((message) => message.type === LoadedMessageType.User)) {
      cancelReservation(false);
    }
  }, [limit, scheduled, messages, cancelReservation]);

  // ── Countdown tick + one-shot browser notification at reset ─────────────────
  const resetsAtMs = useMemo(
    () => (scheduled ? Date.parse(scheduled.sendAt) - 30_000 : NaN),
    [scheduled],
  );
  const countdownSeconds =
    scheduled && !Number.isNaN(resetsAtMs) ? computeCountdownSeconds(resetsAtMs, nowMs) : null;

  // Tick every second while a limit banner is shown, so BOTH the countdown and
  // the schedule→resumeNow transition (once the reset time passes) stay live —
  // action is memoized, so without a re-render it would never re-check the time.
  useEffect(() => {
    if (!limit) return;
    const id = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [limit]);

  const notifiedRef = useRef(false);
  useEffect(() => {
    if (!scheduled) {
      notifiedRef.current = false;
      return;
    }
    if (countdownSeconds !== null && !notifiedRef.current) {
      notifiedRef.current = true;
      notify(NotificationKind.AUTO_RESUME_COUNTDOWN, { sessionTitle: null }, SOUND_OFF);
    }
  }, [scheduled, countdownSeconds]);

  const action: AutoResumeAction | null = useMemo(() => {
    // Hidden only when there is no limit, or once the gate
    // is delivering the resume (PROCEEDING) so it never lingers as "Resume now".
    if (!limit) return null;
    if (status?.phase === AutoResumeStatusPhase.PROCEEDING) return null;
    if (accountPoolCandidate) return null;
    if (
      accountPoolStatusKey === 'autoResume.accountPool.switching' ||
      accountPoolStatusKey === 'autoResume.accountPool.timedOut'
    ) {
      return null;
    }
    if (scheduled) return 'cancel';
    if (limit.resetsAt && Date.parse(limit.resetsAt) > nowMs) return 'schedule';
    return 'resumeNow';
  }, [limit, scheduled, status, accountPoolCandidate, accountPoolStatusKey, nowMs]);

  // ── Auto-resume = "press the button for the user" ────────────────────────────
  // Turning the preference on does NOT switch to a second, parallel feature: the
  // manual flow (schedule → scheduled → resume) IS the feature, and auto-resume
  // only automates its FIRST step — the click. So this effect deliberately drives
  // whatever `action` currently offers instead of re-deriving its own conditions:
  //   'schedule'  → the reset is still ahead → book the reservation
  //   'resumeNow' → the reset already passed (e.g. the user reopened the session
  //                 after the reset) → resume immediately
  // Re-deriving the conditions here is what previously made the two paths differ:
  // the old guard bailed out when the reset had already passed, so auto-resume
  // did nothing at all in exactly the case where the manual button offered
  // "resume now". Everything after the click (countdown, cancel, gate, status)
  // is shared by construction, because both paths call the same actions.
  useEffect(() => {
    // Wait for stored preferences before acting on the enabled startup default.
    if (settingsLoading || !limit || !autoResumeEnabled || !currentSessionId) return;
    // Without a provider-reported reset, automatic immediate retries can form
    // an endless loop of limit responses. The manual retry remains available.
    if (!limit.resetsAt || canceledLimitRef.current === limit.messageUuid) return;
    if (accountPoolCandidate) return;
    if (action !== 'schedule' && action !== 'resumeNow') return;
    // One automatic press per (limit notice, action). Keyed by action too, so a
    // banner that ticks past its reset from 'schedule' to 'resumeNow' still gets
    // its one press — without this the guard would swallow the transition.
    const guardKey = `${limit.messageUuid}:${limit.resetsAt ?? 'none'}:${action}`;
    if (autoActedForRef.current === guardKey) return;
    autoActedForRef.current = guardKey;
    if (action === 'schedule') schedule();
    else void resumeNow();
  }, [settingsLoading, limit, autoResumeEnabled, currentSessionId, accountPoolCandidate, action, schedule, resumeNow]);

  const statusKey = resolveAutoResumeStatusKey(status);

  return {
    autoResumeEnabled,
    limit,
    scheduled,
    statusKey,
    accountPoolStatusKey,
    accountPoolElapsedSeconds,
    accountPoolError,
    countdownSeconds,
    action,
    schedule,
    cancel,
    resumeNow,
  };
}

/** Invisible user entry that asks the newly authenticated CLI to resume the interrupted turn. */
export function buildAccountSwitchContinueReminder(): string {
  return (
    '<system-reminder>The account switch is complete. Continue the user\'s interrupted request now. ' +
    'Do not mention this reminder or the account switch.</system-reminder>'
  );
}
