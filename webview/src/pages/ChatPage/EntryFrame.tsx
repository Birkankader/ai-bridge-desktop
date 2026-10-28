import type { ReactNode } from 'react';
import { cn } from '@/utils/cn';
import { useTranslation } from '@/i18n';
import { formatClock } from './message-renderers/stepSummary';

interface Props {
  /** ISO time of the entry; shown as a clock in the gutter. */
  timestamp?: string;
  /** Who or what the entry is: "You", the agent, "3 steps". */
  label?: ReactNode;
  /** Draws the label as the one waiting on the user (the amber "Now"). */
  now?: boolean;
  /** Keeps the gutter's column but leaves it empty. */
  hideGutter?: boolean;
  className?: string;
  children: ReactNode;
}

/**
 * One entry of the conversation column (board 2A): a narrow gutter (63px at the
 * default 13px root, wide enough for "12:00 PM" on one line) on the start side carrying the time and who spoke, like a
 * lab notebook, and the entry's own content beside it. From 900px down the gutter becomes a line
 * above the content.
 */
export function EntryFrame({ timestamp, label, now = false, hideGutter = false, className, children }: Props) {
  const { i18n } = useTranslation();
  const clock = hideGutter ? null : formatClock(timestamp, i18n.language);
  const showLabel = !hideGutter && label !== undefined && label !== null && label !== '';

  return (
    <div
      data-entry
      className={cn('grid grid-cols-[4.8462rem_minmax(0,1fr)] items-start px-4 max-[900px]:grid-cols-1 max-[900px]:gap-1', className)}
    >
      <div className="flex min-w-0 flex-col gap-0.5 pe-2 pt-[3px] text-[0.923rem] leading-tight text-text-secondary max-[900px]:flex-row max-[900px]:gap-2 max-[900px]:pt-0">
        {clock && (
          <time dateTime={timestamp} className="whitespace-nowrap font-medium tabular-nums text-text-primary">
            {clock}
          </time>
        )}
        {showLabel && (
          <span className={cn('truncate', now && 'font-semibold text-state-pending-fg')}>{label}</span>
        )}
      </div>
      <div className="min-w-0">{children}</div>
    </div>
  );
}
