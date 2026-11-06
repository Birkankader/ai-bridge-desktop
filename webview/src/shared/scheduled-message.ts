/**
 * ScheduledMessage — a "send later" reservation bound to ONE chat session.
 *
 * This is the data contract for the generic scheduled-message engine (the
 * Slack-style "schedule send"): at `sendAt` the core itself sends `message` to
 * the chat (its queue, then its CLI or the built-in agent), with no window
 * taking part. Reservations are bound to a SESSION (not an
 * account) — a session may hold several independent reservations.
 *
 * A message the user schedules can also repeat (`repeat`): `sendAt` is then
 * always its next run, and the reservation stays after each run with its last
 * run, status and failure count (`lastRunAt`, `lastStatus`, `consecutiveFailures`).
 *
 * A higher-level feature (e.g. "auto-resume") creates a reservation and tags it
 * with `kind` so the engine can pick the right pre-send hook. The engine itself
 * knows nothing about the domain decision (quota reset, etc.); that lives in the
 * hook the higher layer registers.
 *
 * Field names are preserved verbatim end-to-end (data-preservation rule in
 * CLAUDE.md): no renaming or structural editing between host and webview.
 *
 * NOTE: This is the only copy of this file (see `shared/CLAUDE.md`).
 */

/**
 * Which higher-level feature created a reservation. Used to select the pre-send
 * hook from the engine's per-kind registry. `AUTO_RESUME` is the first member;
 * more are added as new features build on the engine.
 */
export enum ScheduledMessageKind {
  /** Reservation created by the "auto-resume on limit reset" feature (layer 2). */
  AUTO_RESUME = 'AUTO_RESUME',
  /**
   * A plain "schedule send" the user created directly (from the command palette):
   * an arbitrary message to deliver at an arbitrary time. No pre-send hook is
   * registered for this kind, so the engine falls back to always-proceed and just
   * delivers `message` at `sendAt` — the Slack-style scheduled send.
   */
  USER_SCHEDULED = 'USER_SCHEDULED',
}

/** Progress of the reported-reset timed retry; no phase guarantees quota availability. */
export enum AutoResumeStatusPhase {
  /** Legacy waiting phase retained for protocol compatibility. */
  RETRYING = 'RETRYING',
  /** The scheduled time arrived; a normal continue is being delivered. */
  PROCEEDING = 'PROCEEDING',
  /** The local hook or send admission failed; an admission failure retains the reservation. */
  FAILED = 'FAILED',
}

/** How often a repeating scheduled message runs. */
export enum ScheduledRepeatFrequency {
  /** Every hour at `minute`. */
  HOURLY = 'hourly',
  /** Every day at `time`. */
  DAILY = 'daily',
  /** Monday to Friday at `time`. */
  WEEKDAYS = 'weekdays',
  /** Once a week on `weekday` at `time`. */
  WEEKLY = 'weekly',
}

/** The weekday names a weekly repeat uses, Monday first. */
export const SCHEDULED_REPEAT_WEEKDAYS = [
  'monday',
  'tuesday',
  'wednesday',
  'thursday',
  'friday',
  'saturday',
  'sunday',
] as const;

export type ScheduledRepeatWeekday = (typeof SCHEDULED_REPEAT_WEEKDAYS)[number];

/** How a scheduled message repeats. */
export interface ScheduledRepeat {
  frequency: ScheduledRepeatFrequency;
  /** 0 to 59; `hourly` only. */
  minute?: number;
  /** `HH:MM` on a 24-hour clock; `daily`, `weekdays` and `weekly`. */
  time?: string;
  /** `weekly` only. */
  weekday?: ScheduledRepeatWeekday;
  /** An IANA time zone name, such as `Europe/Istanbul`. */
  timeZone: string;
}

/** What became of the last run of a repeating scheduled message. */
export enum ScheduledRunStatus {
  /** The chat took the message. */
  SENT = 'sent',
  /** The chat refused the send. */
  NOT_SENT = 'notSent',
  /** The app was closed or the computer asleep for longer than the run's grace: not sent. */
  MISSED = 'missed',
  /**
   * The run was due and the chat's folder was not known (a reservation of an
   * older release that names none). The value is from when a window sent it.
   */
  NO_WINDOW = 'noWindow',
}

/** `pausedReason` of a message paused after three sends failed in a row. */
export const SCHEDULED_PAUSED_AFTER_FAILURES = 'failures';

/** `pausedReason` of a message paused because its next run could not be worked out. */
export const SCHEDULED_PAUSED_NO_NEXT_RUN = 'no-next-run';

/** A run of a scheduled message on its way to the chat. */
export interface ScheduledDelivery {
  occurrence: string;
  userMessageId: string;
}

export interface ScheduledMessage {
  /** Reservation id (unique per reservation). */
  id: string;
  /** The session this reservation is bound to. */
  sessionId: string;
  /** ISO 8601 timestamp at which the message should be sent (the next run of a repeating one). */
  sendAt: string;
  /** The message to deliver at `sendAt` (e.g. "continue"). */
  message: string;
  /** Which higher-level feature created this reservation (selects the pre-send hook). */
  kind: ScheduledMessageKind;
  /** ISO 8601 timestamp at which the reservation was created. */
  createdAt: string;
  /**
   * The window (panelId) that created this reservation, when known. A record of
   * where it was made: the core sends the message itself, through no window.
   */
  panelId?: string;
  /** The chat's folder, so the core can send it with no window on the chat. */
  workingDir?: string;
  /**
   * The permission mode of the window when it was scheduled or last edited; a
   * chat whose CLI is running is sent in that CLI's mode instead.
   */
  inputMode?: string;
  /**
   * The run being handed to the chat, until it is settled: which run
   * (`occurrence`, its `sendAt` or `now:<id>` for Run now) and the id the
   * message is sent with (`userMessageId`, the id of its row in the chat).
   */
  delivery?: ScheduledDelivery;
  /** How it repeats. Absent: a one-off message, removed once sent. */
  repeat?: ScheduledRepeat;
  /** A repeating message that does not run until it is resumed. */
  paused?: boolean;
  /** Why it is paused when the user did not do it (`SCHEDULED_PAUSED_AFTER_FAILURES`). */
  pausedReason?: string;
  /** ISO 8601 timestamp of the last run (the due time of a missed one). */
  lastRunAt?: string;
  /** What became of the last run. */
  lastStatus?: ScheduledRunStatus;
  /** Sends the chat refused in a row. */
  consecutiveFailures?: number;
}
