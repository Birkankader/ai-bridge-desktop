import { useId, type HTMLAttributes, type ReactNode } from 'react';

/**
 * The pieces a panel's list is built from, so every list in Settings reads the same way: a group
 * with its heading, an item's facts as label and value in two columns that line up from one item
 * to the next, names as chips and a state as a coloured word.
 */

/** A titled part of a panel's list (the app's own, the user's), with what it says about all of them. */
export function SettingListGroup({ title, badge, description, children }: {
  title: ReactNode;
  /** Beside the title: a state that belongs to the whole group. */
  badge?: ReactNode;
  description?: ReactNode;
  children: ReactNode;
}) {
  const id = useId();
  return (
    <div role="group" aria-labelledby={id} className="pt-4 first:pt-1">
      <div className="flex flex-wrap items-center gap-2">
        <h3 id={id} className="m-0 text-label font-semibold text-text-secondary">{title}</h3>
        {badge}
      </div>
      {description && <p className="m-0 mt-1 text-label leading-relaxed text-text-tertiary">{description}</p>}
      {children}
    </div>
  );
}

/** An item's facts, label on the start side and value after it, the same label width in every item. */
export function DetailList({ children }: { children: ReactNode }) {
  // Hidden while every fact of an item has nothing to say, so no empty gap is left under it.
  return <dl className="m-0 mt-3 space-y-2 empty:hidden">{children}</dl>;
}

/** One fact of a {@link DetailList}. Nothing is drawn while there is nothing to say. */
export function Detail({ label, hint, children }: {
  label: ReactNode;
  /** More about the label, in its tooltip. */
  hint?: string;
  children: ReactNode;
}) {
  return (
    <div className="grid grid-cols-[minmax(0,8.5rem)_minmax(0,1fr)] items-baseline gap-x-4">
      <dt className="text-label text-text-tertiary" title={hint}>{label}</dt>
      <dd className="m-0 min-w-0 text-label leading-relaxed text-text-primary">{children}</dd>
    </div>
  );
}

/** Names (skills, commands, agents) as code chips that wrap. */
export function NameChips({ names }: { names: string[] }) {
  return (
    <span className="inline-flex flex-wrap gap-1.5" dir="ltr">
      {names.map(name => <code key={name}
        className="rounded-md bg-surface-sunken px-1.5 py-px font-mono text-caption text-text-secondary">{name}</code>)}
    </span>
  );
}

export type StatusTone = 'success' | 'pending' | 'warning' | 'error' | 'neutral';

const TONE: Record<StatusTone, string> = {
  success: 'bg-state-success-bg text-state-success-fg',
  pending: 'bg-state-pending-bg text-state-pending-fg',
  warning: 'bg-state-warning-bg text-state-warning-fg',
  error: 'bg-state-error-bg text-state-error-fg',
  neutral: 'bg-surface-sunken text-text-secondary',
};

/** A state in a word, on a tinted pill beside a name. */
export function StatusChip({ tone, children, ...rest }: {
  tone: StatusTone;
  children: ReactNode;
} & Omit<HTMLAttributes<HTMLSpanElement>, 'children'>) {
  return (
    <span {...rest}
      className={`inline-flex h-5 shrink-0 items-center whitespace-nowrap rounded-full px-2 text-caption font-medium leading-none ${TONE[tone]}`}>
      {children}
    </span>
  );
}

/** A sentence that needs the reader before anything else in an item: what is missing, what failed. */
export function ItemNotice({ tone, role, children }: {
  tone: 'pending' | 'warning' | 'error';
  /** `alert` for a failure the reader should hear at once. */
  role?: 'alert' | 'status';
  children: ReactNode;
}) {
  const color = tone === 'error' ? 'text-state-error-fg' : tone === 'warning' ? 'text-state-warning-fg' : 'text-state-pending-fg';
  return <p role={role} className={`m-0 mt-2 break-words text-label leading-relaxed ${color}`}>{children}</p>;
}
