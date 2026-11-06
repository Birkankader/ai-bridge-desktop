import { useEffect, useRef, useState } from 'react';
import { QueueListIcon, UserGroupIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { getBridgeClient } from '@/api/bridge/BridgeClient';
import { MessageType, parseTeamStepError, type NativeTaskPlan, type NativeTaskPlanWarning, type NativeTeamTemplateSaved } from '@/shared';
import { openTeams } from '@/utils/openTeams';
import { TaskPlanStepsEditor, copyPlan, type PlanAgent } from '@/components/TaskPlanSteps';
import { ApprovalPanel } from '../ApprovalPanel';
import type { PendingPermission } from '../../../hooks/usePendingPermissions';

interface Preview {
  plan?: NativeTaskPlan;
  warnings?: NativeTaskPlanWarning[];
  agents?: PlanAgent[];
  parallelLimit?: number;
}

/** What the core said about the plan as it is now: its warnings, or why it cannot run. */
type Checked = { warnings: NativeTaskPlanWarning[]; error?: string };

/** How long the card waits after an edit before it asks the core about the plan. */
const CHECK_DELAY_MS = 250;

const field = 'w-full rounded-[7px] border border-border-default bg-transparent px-2.5 py-1.5 text-[0.9615rem] text-text-primary focus:border-border-focus focus:outline-none';
/**
 * Keeps the plan as it is on the card as a team template: its agents, its number at once and the plan
 * as a skeleton, without the locks. It saves only that; the card still waits for an answer.
 */
function SaveAsTemplate({ plan }: { plan: NativeTaskPlan }) {
  const { t } = useTranslation('chat');
  const [naming, setNaming] = useState(false);
  const [name, setName] = useState('');
  const [result, setResult] = useState<{ saved?: string; teamId?: string; error?: string }>({});
  const save = async () => {
    const chosen = name.trim();
    if (!chosen) return;
    const agents = [...new Set(plan.steps.map(step => step.agent).filter((agent): agent is string => Boolean(agent)))];
    try {
      const answer = await getBridgeClient().request<NativeTeamTemplateSaved | undefined>(
        MessageType.CREATE_NATIVE_TEAM_TEMPLATE,
        { name: chosen, agents, maxParallel: plan.max_parallel, plan },
      );
      setResult({ saved: chosen, teamId: answer?.template?.id });
      setNaming(false);
      setName('');
    } catch (error) {
      setResult({ error: error instanceof Error ? error.message : String(error) });
    }
  };
  return (
    <div data-plan-template className="space-y-1">
      {naming ? (
        <div className="flex flex-wrap items-center gap-2">
          <input
            autoFocus
            value={name}
            aria-label={t('native.taskPlan.templateName')}
            placeholder={t('native.taskPlan.templateName')}
            onChange={(event) => setName(event.target.value)}
            onKeyDown={(event) => {
              // These keys belong to the name, not to the card's own answers.
              if (event.key === 'Enter') { event.preventDefault(); event.stopPropagation(); void save(); }
              if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); setNaming(false); }
            }}
            className={`${field} min-w-0 flex-1 basis-40`}
          />
          <button type="button" disabled={!name.trim()} onClick={() => { void save(); }} className="rounded-md border border-border-default px-2 py-1 text-sm text-text-primary hover:bg-surface-hover disabled:opacity-40">
            {t('native.taskPlan.templateSave')}
          </button>
          <button type="button" onClick={() => setNaming(false)} className="rounded-md px-2 py-1 text-sm text-text-secondary hover:bg-surface-hover">
            {t('native.taskPlan.templateCancel')}
          </button>
        </div>
      ) : (
        <button type="button" onClick={() => { setNaming(true); setResult({}); }} className="flex items-center gap-1.5 rounded-md px-2 py-1 text-sm text-text-secondary hover:bg-surface-hover [&>svg]:h-4 [&>svg]:w-4">
          <UserGroupIcon aria-hidden="true" />
          {t('native.taskPlan.saveTemplate')}
        </button>
      )}
      {result.saved && (
        <p role="status" className="m-0 flex flex-wrap items-center gap-x-2 text-xs text-text-secondary">
          {t('native.taskPlan.templateSaved', { name: result.saved })}
          <button type="button" onClick={() => openTeams({ teamId: result.teamId })} className="rounded px-1 text-xs text-text-primary underline hover:bg-surface-hover">
            {t('native.taskPlan.openInTeams')}
          </button>
        </p>
      )}
      {result.error && <p role="alert" className="m-0 text-xs text-state-error-fg">{parseTeamStepError(result.error).message}</p>}
    </div>
  );
}

/**
 * The lead's plan of child tasks, before any of them starts. The user changes the goal, the steps'
 * titles, instructions, agents, files and order, which steps wait for which and what each starts
 * from, adds and deletes steps and locks the ones a later plan of this chat must keep. Every edit is
 * checked by the core, which checks it the same way when the plan is approved; the card only shows
 * what the core says. Rejecting, with or without a reason, goes back to the agent.
 */
export function TaskPlanCard({ permission, onApprove, onReject }: {
  permission: PendingPermission;
  onApprove: (plan: NativeTaskPlan) => void | Promise<boolean>;
  onReject: (reason?: string) => void | Promise<boolean>;
}) {
  const { t } = useTranslation('chat');
  const preview: Preview = permission.nativePreview && typeof permission.nativePreview === 'object'
    ? permission.nativePreview as Preview : {};
  const agents = preview.agents ?? [];
  const limit = Math.max(1, preview.parallelLimit ?? 1);
  const [plan, setPlan] = useState<NativeTaskPlan>(() => preview.plan ? copyPlan(preview.plan) : { goal: '', steps: [] });
  const [checked, setChecked] = useState<Checked>({ warnings: preview.warnings ?? [] });
  const edited = useRef(false);

  useEffect(() => {
    if (!edited.current) return;
    let current = true;
    const timer = setTimeout(() => {
      getBridgeClient()
        .request<{ warnings?: NativeTaskPlanWarning[] }>(MessageType.CHECK_NATIVE_TASK_PLAN, { requestId: permission.controlRequestId, plan })
        .then((answer) => { if (current) setChecked({ warnings: answer?.warnings ?? [] }); })
        .catch((error: unknown) => {
          if (current) setChecked({ warnings: [], error: error instanceof Error ? error.message : String(error) });
        });
    }, CHECK_DELAY_MS);
    return () => { current = false; clearTimeout(timer); };
  }, [plan, permission.controlRequestId]);

  const change = (next: NativeTaskPlan) => {
    edited.current = true;
    setPlan(next);
  };

  const approve = () => { void onApprove(plan); };
  const reject = (reason?: string) => onReject(reason);

  const editor = (
    <TaskPlanStepsEditor value={plan} onChange={change} agents={agents} parallelLimit={limit} actions={<SaveAsTemplate plan={plan} />} />
  );

  const findings = (checked.error || checked.warnings.length > 0) ? (
    <div data-task-plan-findings className="space-y-1 text-[0.9230rem]">
      {checked.error && <p role="status" className="m-0 text-state-error-fg">{t('native.taskPlan.invalid', { error: checked.error })}</p>}
      {checked.warnings.map(warning => (
        <p key={warning.steps.join('\u0000')} className="m-0 text-text-secondary">
          {t('native.taskPlan.overlap', { first: warning.steps[0], second: warning.steps[1] })}
        </p>
      ))}
    </div>
  ) : undefined;

  return (
    <ApprovalPanel
      busy={permission.status === 'sending'}
      error={permission.error}
      title={t('native.taskPlan.title')}
      icon={<QueueListIcon />}
      subtitle={preview.plan?.goal || undefined}
      notice={t('native.taskPlan.note')}
      preview={editor}
      beforeOptions={findings}
      options={[
        { key: '1', label: t('native.taskPlan.approve') },
        { key: '2', label: t('native.taskPlan.reject') },
      ]}
      onOptionSelect={(index) => { if (index === 0) approve(); else void reject(); }}
      textareaPlaceholder={t('native.taskPlan.rejectPlaceholder')}
      onTextSubmit={(reason) => reject(reason)}
      onCancel={() => { void reject(); }}
    />
  );
}
