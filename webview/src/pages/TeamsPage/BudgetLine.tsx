import type { NativeBudget } from '@/shared';

/**
 * How much of a shared budget (the agents' descriptions on every request, the skills' list in the
 * prompt) the enabled items use: one line of words and a thin bar under it. The words say it all;
 * the bar is decoration.
 */
export function BudgetLine({ budget, label, over }: { budget: NativeBudget; label: string; over: boolean }) {
  const share = budget.max > 0 ? Math.min(1, budget.used / budget.max) : 0;
  const warn = over || budget.used > budget.max;
  return (
    <div data-budget className="space-y-1">
      <p className={`m-0 text-xs ${warn ? 'text-state-warning-fg' : 'text-text-secondary'}`}>{label}</p>
      <div aria-hidden="true" className="h-1 overflow-hidden rounded-full bg-surface-hover">
        <div className={`h-full rounded-full ${warn ? 'bg-state-warning-fg' : 'bg-accent-primary'}`} style={{ width: `${share * 100}%` }} />
      </div>
    </div>
  );
}

/** A budget in KiB with at most one decimal, for the line's words. */
export function budgetWords(budget: NativeBudget): { used: string; max: string } {
  const kib = (bytes: number) => (Math.round((bytes / 1024) * 10) / 10).toString();
  return { used: kib(budget.used), max: kib(budget.max) };
}
