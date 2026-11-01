import { useState, type ReactNode } from 'react';
import { ChevronRightIcon } from '@heroicons/react/20/solid';
import { useTranslation } from '@/i18n';
import { cn } from '@/utils/cn';
import { StepGroupContext } from './message-renderers/ToolRenderers/common';
import { EntryFrame } from './EntryFrame';
import type { StepRunSummary } from './groupStepRuns';

interface Props {
  summary: StepRunSummary;
  /** The group's compact operations, each a full message row. */
  children: ReactNode;
}

/** Running and unhappy states open by default; a completed group stays out of the way. */
function startsOpen(status: StepRunSummary['status']): boolean {
  return status === 'running' || status === 'failed' || status === 'declined';
}

/**
 * Consecutive tool steps as one card (readability brief, 30 Oct 2026). The card
 * is titled by what the tools actually did, folds to that one line, and keeps
 * its full rows — commands, output, paths, timing — when opened.
 *
 * The reader's own fold choice wins: a group they closed stays closed when a
 * later result fails, and the summary then carries the failed status. A group
 * never claims the task succeeded: "completed" means only that every call has a
 * successful result.
 */
export function StepGroup({ summary, children }: Props) {
  const { t } = useTranslation('chat');
  const [toggled, setToggled] = useState<boolean | null>(null);
  const open = toggled ?? startsOpen(summary.status);
  const unhappy = summary.status === 'failed' || summary.status === 'declined';

  return (
    <EntryFrame>
      <details
        data-step-group
        data-status={summary.status}
        open={open}
        className="my-1.5 overflow-hidden rounded-[10px] border border-border-default bg-surface-raised"
      >
        <summary
          onClick={(event) => {
            // Controlled through state so the reader's fold survives result
            // updates; `details` itself would otherwise keep its last native state.
            event.preventDefault();
            setToggled(current => !(current ?? startsOpen(summary.status)));
          }}
          className="flex min-h-[34px] cursor-pointer list-none items-center gap-2.5 px-3 text-start text-[1.0385rem] text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus [&::-webkit-details-marker]:hidden"
        >
          <ChevronRightIcon
            aria-hidden="true"
            className={cn('h-3.5 w-3.5 shrink-0 text-text-tertiary transition-transform', open && 'rotate-90')}
          />
          <span className="min-w-0 truncate">{t(`stepGroup.${summary.kind}`)}</span>
          {summary.status !== 'completed' && (
            <span className={cn(
              'shrink-0 text-[0.9615rem]',
              unhappy ? 'font-medium text-state-error-fg' : 'text-text-secondary',
            )}>
              {t(`stepGroup.status.${summary.status}`)}
            </span>
          )}
          <span className="ms-auto shrink-0 ps-3 text-[0.9615rem] tabular-nums text-text-secondary">
            {t('entry.steps', { count: summary.count })}
          </span>
        </summary>
        <div data-step-group-body className="border-t border-border-subtle">
          <StepGroupContext.Provider value>{children}</StepGroupContext.Provider>
        </div>
      </details>
    </EntryFrame>
  );
}
