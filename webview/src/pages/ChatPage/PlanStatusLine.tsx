import { useId, useState } from 'react';
import { ChevronRightIcon } from '@heroicons/react/20/solid';
import { useTranslation } from '@/i18n';
import type { EngineEvent } from '@/shared';
import { cn } from '@/utils/cn';
import { PlanStepRow } from './message-renderers/NativePlanNotice';

export type NativePlan = Extract<EngineEvent, { type: 'plan_updated' }>;

/**
 * The latest plan a native conversation recorded, or undefined when it has none.
 * `plan_updated` replaces the previous plan, so the last one is the plan.
 */
export function latestPlanOf(messages: readonly { nativePlan?: NativePlan }[]): NativePlan | undefined {
  for (let index = messages.length - 1; index >= 0; index--) {
    const plan = messages[index].nativePlan;
    if (plan) return plan;
  }
  return undefined;
}

/**
 * A compact "Plan 2/4 · next step" line directly above the composer while the
 * agent is running or waiting and the plan has unfinished steps (readability
 * brief, "Plan"). Clicking it opens the whole list; a finished plan, and a plan
 * left unfinished after the run ended, leave no line behind (the plan itself
 * stays in the transcript).
 */
export function PlanStatusLine({ plan, active = true }: { plan: NativePlan | undefined; active?: boolean }) {
  const { t } = useTranslation('chat');
  const bodyId = useId();
  const [open, setOpen] = useState(false);
  if (!active || !plan || plan.steps.length === 0) return null;
  const done = plan.steps.filter(step => step.status === 'done').length;
  const finished = done === plan.steps.length;
  if (finished) return null;
  const current = plan.steps.find(step => step.status === 'in_progress')
    ?? plan.steps.find(step => step.status !== 'done');
  return (
    <div data-plan-line className="flex flex-col gap-1 py-1">
      {open && (
        <div id={bodyId} data-plan-list className="max-h-[40vh] overflow-auto rounded-lg border border-border-default bg-surface-raised px-3 py-2 shadow-token-md">
          <ol className="m-0 list-none space-y-1 p-0 text-[0.9615rem]">
            {plan.steps.map((step, index) => <PlanStepRow key={index} step={step} />)}
          </ol>
        </div>
      )}
      <button
        type="button"
        aria-expanded={open}
        aria-controls={open ? bodyId : undefined}
        onClick={() => setOpen(value => !value)}
        className="flex min-h-[28px] w-full items-center gap-2 rounded-md px-2 text-start text-[1.0385rem] text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
      >
        <span className="shrink-0 font-medium text-text-primary">
          {t('native.plan.progress', { done, total: plan.steps.length })}
        </span>
        {current && <span aria-hidden="true" className="shrink-0 text-text-tertiary">·</span>}
        {current && <span className="min-w-0 truncate">{current.step}</span>}
        <ChevronRightIcon aria-hidden="true" className={cn('ms-auto h-3.5 w-3.5 shrink-0 transition-transform', open ? 'rotate-90' : '-rotate-90')} />
      </button>
    </div>
  );
}
