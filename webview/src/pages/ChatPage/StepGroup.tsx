import { Children, useEffect, useRef, type ReactNode } from 'react';
import { ChevronRightIcon } from '@heroicons/react/20/solid';
import { useTranslation } from '@/i18n';
import { cn } from '@/utils/cn';
import { StepGroupContext } from './message-renderers/ToolRenderers/common';
import { EntryFrame } from './EntryFrame';
import { CHAT_FIND_REVEAL_EVENT } from './find/findInTranscript';
import type { StepRunSummary } from './groupStepRuns';
import type { LedgerRecordAttributes } from './ledgerRecord';
import { useRememberedOpen } from './rememberedOpen';

interface Props {
  summary: StepRunSummary;
  /** What the reader's fold is remembered under: the id of the group's first entry. */
  entryId?: string;
  /** The group's compact operations, each a full message row. */
  children: ReactNode;
  /** Where the group's first step stands in its record, for the Ledger view's margin. */
  record?: LedgerRecordAttributes;
}

/** A run longer than this shows its latest steps only, so it keeps one height while it grows. */
const MAX_SHOWN_STEPS = 8;

/**
 * Consecutive tool steps, one line each: which file was read, what was searched for,
 * which command ran and how it ended. The line above them counts the run ("Read 3
 * files, edited 4 files, ran 2 commands") and folds it away.
 *
 * It is folded until the reader opens it, while it runs too: the line keeps count, and says
 * when a call failed. An opened long run draws its latest steps and says how many came before
 * them; a click brings those back. A group never claims the task succeeded: "completed" means only
 * that every call has a successful result.
 *
 * The reader's choice survives leaving the chat and coming back (`rememberedOpen`).
 * Find in chat opens a group, all of it, when it reaches a match inside.
 */
export function StepGroup({ summary, entryId, children, record }: Props) {
  const { t, i18n } = useTranslation('chat');
  const [choice, setChoice] = useRememberedOpen(entryId && `steps-${entryId}`);
  const open = choice ?? false;
  const [allChosen, setAllChosen] = useRememberedOpen(entryId && `steps-all-${entryId}`);
  const steps = Children.toArray(children);
  // The line that says how many are left out stands in for one step.
  const leftOut = steps.length > MAX_SHOWN_STEPS && !allChosen ? steps.length - MAX_SHOWN_STEPS + 1 : 0;
  const details = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    const element = details.current;
    if (!element) return;
    const reveal = () => {
      setChoice(true);
      setAllChosen(true);
    };
    element.addEventListener(CHAT_FIND_REVEAL_EVENT, reveal);
    return () => element.removeEventListener(CHAT_FIND_REVEAL_EVENT, reveal);
  }, [setChoice, setAllChosen]);
  const unhappy = summary.status === 'failed' || summary.status === 'declined';
  const parts = [
    summary.read.size > 0 && t('stepGroup.parts.read', { count: summary.read.size }),
    summary.searched > 0 && t('stepGroup.parts.searched', { count: summary.searched }),
    summary.edited.size > 0 && t('stepGroup.parts.edited', { count: summary.edited.size }),
    summary.commands > 0 && t('stepGroup.parts.ran', { count: summary.commands }),
    summary.other > 0 && t('stepGroup.parts.other', { count: summary.other }),
  ].filter(Boolean).join(t('stepGroup.separator'));
  const title = parts.charAt(0).toLocaleUpperCase(i18n.language) + parts.slice(1);

  return (
    <EntryFrame record={record}>
      <details
        ref={details}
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
            setChoice(!open);
          }}
          className="flex min-h-[34px] cursor-pointer list-none items-center gap-2.5 px-3 text-start text-body-sm text-text-secondary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus [&::-webkit-details-marker]:hidden"
        >
          <ChevronRightIcon
            aria-hidden="true"
            className={cn('h-3.5 w-3.5 shrink-0 text-text-tertiary transition-transform', open && 'rotate-90')}
          />
          <span className="min-w-0 truncate">{title}</span>
          {summary.status !== 'completed' && (
            <span className={cn(
              'shrink-0 text-body-sm',
              unhappy ? 'font-medium text-state-error-fg' : 'text-text-secondary',
            )}>
              {summary.status === 'failed'
                ? t('stepGroup.parts.failed', { count: summary.failed })
                : t(`stepGroup.status.${summary.status}`)}
            </span>
          )}
          <span className="ms-auto shrink-0 ps-3 text-body-sm tabular-nums text-text-secondary">
            {t('entry.steps', { count: summary.count })}
          </span>
        </summary>
        <div data-step-group-body className="border-t border-border-subtle">
          {leftOut > 0 && (
            <button
              type="button"
              data-earlier-steps
              onClick={() => setAllChosen(true)}
              className="flex h-[30px] w-full items-center px-3 ps-[2.375rem] text-start text-body-sm text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
            >
              {t('stepGroup.showEarlier', { count: leftOut })}
            </button>
          )}
          {/* A step left out stays mounted, hidden: find in chat reaches it, and showing it again
              brings back the detail the reader had open. */}
          <StepGroupContext.Provider value>
            {steps.map((step, index) => (
              <div key={(step as { key?: string | null }).key ?? index} hidden={index < leftOut}>{step}</div>
            ))}
          </StepGroupContext.Provider>
        </div>
      </details>
    </EntryFrame>
  );
}
