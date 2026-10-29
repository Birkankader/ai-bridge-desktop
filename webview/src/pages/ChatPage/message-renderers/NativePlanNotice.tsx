import { useTranslation } from '@/i18n';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { InputModeValues } from '@/types/chatInput';
import type { EngineEvent } from '@/shared';

export function NativePlanNotice({ plan }: { plan: Extract<EngineEvent, { type: 'plan_updated' }> }) {
  const { t } = useTranslation('chat');
  const session = useSessionContextOrNull();
  const canApply = session?.inputMode === InputModeValues.PLAN;
  return <div role="status" className="my-3 space-y-2 rounded-lg border border-border-default/50 bg-surface-hover px-4 py-3 text-sm text-text-secondary">
    <p className="font-medium">{t('native.plan.title')}</p>
    <ol className="space-y-1">
      {plan.steps.map((step, index) => <li key={index} className="flex gap-2">
        <span aria-hidden="true" className="font-mono">{step.status === 'done' ? '[x]' : step.status === 'in_progress' ? '[~]' : '[ ]'}</span>
        <span className={step.status === 'done' ? 'line-through opacity-70' : ''}>{step.step}</span>
      </li>)}
    </ol>
    {canApply && <button type="button" className="rounded border border-border-default px-3 py-1.5 text-xs"
      onClick={() => session?.setInputMode(InputModeValues.ASK_BEFORE_EDIT)}>{t('native.plan.apply')}</button>}
  </div>;
}
