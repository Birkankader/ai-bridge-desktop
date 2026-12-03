/** What a chat is doing for the user right now, when it is more than idle. */
export type RailStatus = 'waiting' | 'running';

interface Props {
  status: RailStatus;
  /** The words for a screen reader. Left out, the mark is decoration beside words that say it. */
  label?: string;
  className?: string;
}

/**
 * The rail's mark of a chat at work: a turning ring while it runs, an amber dot while it
 * waits for the user. Its shape differs from the steady dot of an unread chat, so "this
 * one is working" is never mistaken for "something happened here".
 */
export function RailStatusMark({ status, label, className = '' }: Props) {
  const a11y = label ? { role: 'img', 'aria-label': label } : { 'aria-hidden': true as const };
  if (status === 'waiting') {
    return (
      <span
        {...a11y}
        data-rail-status="waiting"
        className={`h-[8px] w-[8px] shrink-0 rounded-full bg-state-warning-fg ring-[3px] ring-state-warning-fg/25 ${className}`}
      />
    );
  }
  return (
    <svg
      {...a11y}
      data-rail-status="running"
      width="12"
      height="12"
      viewBox="0 0 16 16"
      fill="none"
      className={`rail-status-spin shrink-0 text-accent-primary motion-safe:animate-spin ${className}`}
    >
      <circle cx="8" cy="8" r="6" stroke="currentColor" strokeOpacity="0.25" strokeWidth="2.25" />
      <path d="M8 2a6 6 0 0 1 6 6" stroke="currentColor" strokeWidth="2.25" strokeLinecap="round" />
    </svg>
  );
}
