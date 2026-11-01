import type { ReactNode } from 'react';
import { cn } from '@/utils/cn';

interface Props {
  /** Who or what the entry is: "You", the agent, "3 steps". Read out, not drawn: the side a message is on says it. */
  label?: ReactNode;
  /** Draws the label as the one waiting on the user (the amber "Now"). */
  now?: boolean;
  className?: string;
  children: ReactNode;
}

/** One entry of the conversation column: its content across the column's width. */
export function EntryFrame({ label, now = false, className, children }: Props) {
  const hasLabel = label !== undefined && label !== null && label !== '';
  return (
    <div data-entry className={cn('px-4', className)}>
      {hasLabel && (
        <span className={now ? 'mb-1 block text-[0.923rem] font-semibold leading-tight text-state-pending-fg' : 'sr-only'}>{label}</span>
      )}
      {children}
    </div>
  );
}
