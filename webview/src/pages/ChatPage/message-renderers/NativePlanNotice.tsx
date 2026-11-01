import { useTranslation } from '@/i18n';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { InputModeValues } from '@/types/chatInput';
import type { EngineEvent } from '@/shared';
import { ArrowPathIcon, CheckCircleIcon, ClockIcon } from '@heroicons/react/24/outline';
import { EntryFrame } from '../EntryFrame';

type PlanStep = Extract<EngineEvent, { type: 'plan_updated' }>['steps'][number];

const STATUS_STYLE: Record<PlanStep['status'], string> = {
  done: 'text-state-success-fg',
  in_progress: 'text-state-pending-fg',
  pending: 'text-text-tertiary',
};

const STATUS_ICON: Record<PlanStep['status'], typeof ClockIcon> = {
  done: CheckCircleIcon,
  in_progress: ArrowPathIcon,
  pending: ClockIcon,
};

/** One plan step: a real status glyph with its name for assistive tech. */
export function PlanStepRow({ step }: { step: PlanStep }) {
  const { t } = useTranslation('chat');
  const Icon = STATUS_ICON[step.status];
  return (
    <li className="flex items-baseline gap-2">
      <span data-plan-status={step.status} className={`shrink-0 ${STATUS_STYLE[step.status]}`}>
        <Icon aria-hidden="true" className="h-4 w-4 translate-y-[0.2rem]" />
        <span className="sr-only">{t(`native.plan.status.${step.status}`)}</span>
      </span>
      <span className={step.status === 'done' ? 'text-text-secondary line-through decoration-1' : 'text-text-primary'}>{step.step}</span>
    </li>
  );
}

/**
 * The plan the model recorded, in the transcript's own column (readability
 * brief, "Plan"): real status icons, the step list, and the way out of plan
 * mode. The `update_plan` tool row is not drawn beside it — this is that call's
 * result; its journal entry stays in the records.
 */
export function NativePlanNotice({ plan }: { plan: Extract<EngineEvent, { type: 'plan_updated' }> }) {
  const { t } = useTranslation('chat');
  const session = useSessionContextOrNull();
  const canApply = session?.inputMode === InputModeValues.PLAN;
  return <EntryFrame>
    <div role="status" className="my-1.5 space-y-2 rounded-lg border border-border-default/50 bg-surface-hover px-4 py-3 text-sm text-text-secondary">
      <p className="m-0 font-medium text-text-primary">{t('native.plan.title')}</p>
      <ol className="m-0 space-y-1 list-none p-0">
        {plan.steps.map((step, index) => <PlanStepRow key={index} step={step} />)}
      </ol>
      {canApply && <button type="button" className="rounded border border-border-default px-3 py-1.5 text-xs"
        onClick={() => session?.setInputMode(InputModeValues.ASK_BEFORE_EDIT)}>{t('native.plan.apply')}</button>}
    </div>
  </EntryFrame>;
}
