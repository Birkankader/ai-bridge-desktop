import { useEffect, useRef, type ReactNode } from 'react';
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

/**
 * Consecutive tool steps as one line, as in Claude Code: "Read 3 files, edited 4
 * files, ran 2 commands". It counts up while the agent works and keeps its full
 * rows — commands, output, paths, timing — when opened.
 *
 * It stays folded until the reader opens it, also while it runs and when a call
 * fails: the line says how many failed, and an approval has its own card above
 * the composer. A group never claims the task succeeded: "completed" means only
 * that every call has a successful result.
 *
 * The reader's fold survives leaving the chat and coming back (`rememberedOpen`).
 * Find in chat opens a group when it reaches a match inside.
 */
export function StepGroup({ summary, entryId, children, record }: Props) {
  const { t, i18n } = useTranslation('chat');
  const [choice, setChoice] = useRememberedOpen(entryId && `steps-${entryId}`);
  const open = choice ?? false;
  const details = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    const element = details.current;
    if (!element) return;
    const reveal = () => setChoice(true);
    element.addEventListener(CHAT_FIND_REVEAL_EVENT, reveal);
    return () => element.removeEventListener(CHAT_FIND_REVEAL_EVENT, reveal);
  }, [setChoice]);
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
          className="flex min-h-[34px] cursor-pointer list-none items-center gap-2.5 px-3 text-start text-title text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus [&::-webkit-details-marker]:hidden"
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
          <StepGroupContext.Provider value>{children}</StepGroupContext.Provider>
        </div>
      </details>
    </EntryFrame>
  );
}
