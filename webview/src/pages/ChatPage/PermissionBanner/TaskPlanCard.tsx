import { useEffect, useRef, useState } from 'react';
import { ArrowDownIcon, ArrowUpIcon, LockClosedIcon, LockOpenIcon, PlusIcon, QueueListIcon, TrashIcon, UserGroupIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { getBridgeClient } from '@/api/bridge/BridgeClient';
import { MessageType, type NativeTaskPlan, type NativeTaskPlanStep, type NativeTaskPlanWarning } from '@/shared';
import { ApprovalPanel } from '../ApprovalPanel';
import type { PendingPermission } from '../../../hooks/usePendingPermissions';

interface PlanAgent {
  name: string;
  description?: string;
  readOnly?: boolean;
}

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

const copy = (plan: NativeTaskPlan): NativeTaskPlan => JSON.parse(JSON.stringify(plan)) as NativeTaskPlan;

function freeId(steps: NativeTaskPlanStep[]): string {
  const taken = new Set(steps.map(step => step.id));
  let n = steps.length + 1;
  while (taken.has(`step-${n}`)) n += 1;
  return `step-${n}`;
}

const field = 'w-full rounded-[7px] border border-border-default bg-transparent px-2.5 py-1.5 text-[0.9615rem] text-text-primary focus:border-border-focus focus:outline-none';
const label = 'block text-xs font-medium text-text-secondary';
const iconButton = 'grid h-7 w-7 shrink-0 place-items-center rounded-md text-text-secondary hover:bg-surface-hover disabled:opacity-40 [&>svg]:h-4 [&>svg]:w-4';

/** One glob per line. The text is kept as typed, so a line being written does not vanish. */
function ScopeField({ id, scope, onChange }: { id: string; scope: string[]; onChange: (scope: string[]) => void }) {
  const { t } = useTranslation('chat');
  const [text, setText] = useState(scope.join('\n'));
  return (
    <label className={label}>
      {t('native.taskPlan.scope')}
      <textarea
        data-plan-scope={id}
        dir="ltr"
        rows={Math.min(4, Math.max(1, text.split('\n').length))}
        value={text}
        placeholder={t('native.taskPlan.scopeAll')}
        onChange={(event) => {
          setText(event.target.value);
          onChange(event.target.value.split('\n').map(line => line.trim()).filter(Boolean));
        }}
        className={`${field} mt-1 resize-none font-mono text-[0.8846rem]`}
      />
    </label>
  );
}

/**
 * Keeps the plan as it is on the card as a team template: its agents, its number at once and the plan
 * as a skeleton, without the locks. It saves only that; the card still waits for an answer.
 */
function SaveAsTemplate({ plan }: { plan: NativeTaskPlan }) {
  const { t } = useTranslation('chat');
  const [naming, setNaming] = useState(false);
  const [name, setName] = useState('');
  const [result, setResult] = useState<{ saved?: string; error?: string }>({});
  const save = async () => {
    const chosen = name.trim();
    if (!chosen) return;
    const agents = [...new Set(plan.steps.map(step => step.agent).filter((agent): agent is string => Boolean(agent)))];
    try {
      await getBridgeClient().request(MessageType.CREATE_NATIVE_TEAM_TEMPLATE, { name: chosen, agents, maxParallel: plan.max_parallel, plan });
      setResult({ saved: chosen });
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
      {result.saved && <p role="status" className="m-0 text-xs text-text-secondary">{t('native.taskPlan.templateSaved', { name: result.saved })}</p>}
      {result.error && <p role="alert" className="m-0 text-xs text-state-error-fg">{result.error}</p>}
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
  const [plan, setPlan] = useState<NativeTaskPlan>(() => preview.plan ? copy(preview.plan) : { goal: '', steps: [] });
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

  const change = (next: (plan: NativeTaskPlan) => NativeTaskPlan) => {
    edited.current = true;
    setPlan(current => next(copy(current)));
  };
  const update = (index: number, patch: Partial<NativeTaskPlanStep>) => change((next) => {
    next.steps[index] = { ...next.steps[index], ...patch };
    return next;
  });
  const move = (index: number, by: number) => change((next) => {
    const [step] = next.steps.splice(index, 1);
    next.steps.splice(index + by, 0, step);
    return next;
  });
  // A deleted step is no longer waited for or started from.
  const remove = (index: number) => change((next) => {
    const [gone] = next.steps.splice(index, 1);
    next.steps = next.steps.map(step => ({
      ...step,
      depends_on: step.depends_on.filter(id => id !== gone.id),
      base: step.base === gone.id ? 'source' : step.base,
    }));
    return next;
  });
  const add = () => change((next) => {
    next.steps.push({ id: freeId(next.steps), title: '', prompt: '', context: '', scope: [], read_only: false, depends_on: [], base: 'source', locked: false });
    return next;
  });
  const toggleDependency = (index: number, id: string) => change((next) => {
    const step = next.steps[index];
    const waiting = step.depends_on.includes(id);
    step.depends_on = waiting ? step.depends_on.filter(other => other !== id) : [...step.depends_on, id];
    if (waiting && step.base === id) step.base = 'source';
    return next;
  });

  const approve = () => { void onApprove(plan); };
  const reject = (reason?: string) => onReject(reason);

  const editor = (
    <div data-task-plan className="space-y-3">
      <label className={label}>
        {t('native.taskPlan.goal')}
        <input value={plan.goal} onChange={(event) => change((next) => ({ ...next, goal: event.target.value }))} className={`${field} mt-1`} />
      </label>
      <label className={`${label} flex items-center gap-2`}>
        {t('native.taskPlan.parallel')}
        <input
          type="number"
          min={1}
          max={limit}
          value={plan.max_parallel ?? limit}
          onChange={(event) => {
            const value = Number(event.target.value);
            change((next) => ({ ...next, max_parallel: Number.isFinite(value) ? value : undefined }));
          }}
          className={`${field} w-16`}
        />
        <span className="font-normal">{t('native.taskPlan.parallelHint', { limit })}</span>
      </label>
      <h3 className="m-0 text-sm font-semibold text-text-primary">{t('native.taskPlan.steps')}</h3>
      <ol className="m-0 list-none space-y-2.5 p-0">
        {plan.steps.map((step, index) => {
          const agent = agents.find(candidate => candidate.name === step.agent);
          const others = plan.steps.filter(other => other.id !== step.id);
          const bases = plan.steps.filter(other => step.depends_on.includes(other.id) && !other.read_only);
          return (
            <li key={step.id} data-plan-step={step.id} className="space-y-2 rounded-[10px] border border-border-subtle p-2.5">
              <div className="flex items-center gap-1.5">
                <span dir="ltr" className="shrink-0 rounded bg-surface-hover px-1.5 py-0.5 font-mono text-xs text-text-secondary">{step.id}</span>
                <input
                  aria-label={t('native.taskPlan.stepTitle', { id: step.id })}
                  value={step.title}
                  onChange={(event) => update(index, { title: event.target.value })}
                  className={`${field} min-w-0 flex-1`}
                />
                <button type="button" className={iconButton} disabled={index === 0} onClick={() => move(index, -1)} aria-label={t('native.taskPlan.moveUp', { id: step.id })}>
                  <ArrowUpIcon />
                </button>
                <button type="button" className={iconButton} disabled={index === plan.steps.length - 1} onClick={() => move(index, 1)} aria-label={t('native.taskPlan.moveDown', { id: step.id })}>
                  <ArrowDownIcon />
                </button>
                <button
                  type="button"
                  className={`${iconButton} ${step.locked ? 'text-state-pending-fg' : ''}`}
                  aria-pressed={step.locked}
                  onClick={() => update(index, { locked: !step.locked })}
                  aria-label={t(step.locked ? 'native.taskPlan.unlock' : 'native.taskPlan.lock', { id: step.id })}
                >
                  {step.locked ? <LockClosedIcon /> : <LockOpenIcon />}
                </button>
                <button type="button" className={iconButton} onClick={() => remove(index)} aria-label={t('native.taskPlan.remove', { id: step.id })}>
                  <TrashIcon />
                </button>
              </div>
              <div className="flex flex-wrap items-end gap-3">
                <label className={label}>
                  {t('native.taskPlan.agent')}
                  <select
                    value={step.agent ?? ''}
                    onChange={(event) => update(index, { agent: event.target.value || undefined })}
                    className={`${field} mt-1 w-auto`}
                  >
                    <option value="">{t('native.taskPlan.generalAgent')}</option>
                    {agents.map(candidate => <option key={candidate.name} value={candidate.name} title={candidate.description}>{candidate.name}</option>)}
                  </select>
                </label>
                <label className={`${label} flex items-center gap-1.5 pb-1.5`}>
                  <input
                    type="checkbox"
                    checked={step.read_only || !!agent?.readOnly}
                    disabled={!!agent?.readOnly}
                    onChange={(event) => update(index, { read_only: event.target.checked })}
                  />
                  {t('native.taskPlan.readOnly')}
                </label>
              </div>
              <label className={label}>
                {t('native.taskPlan.instructions')}
                <textarea rows={3} value={step.prompt} onChange={(event) => update(index, { prompt: event.target.value })} className={`${field} mt-1 resize-y`} />
              </label>
              <ScopeField id={step.id} scope={step.scope} onChange={(scope) => update(index, { scope })} />
              {others.length > 0 && (
                <fieldset className="m-0 border-0 p-0">
                  <legend className={label}>{t('native.taskPlan.waitsFor')}</legend>
                  <div className="mt-1 flex flex-wrap gap-x-3 gap-y-1">
                    {others.map(other => (
                      <label key={other.id} className="flex items-center gap-1 text-[0.9230rem] text-text-primary">
                        <input type="checkbox" checked={step.depends_on.includes(other.id)} onChange={() => toggleDependency(index, other.id)} />
                        <span dir="ltr" className="font-mono text-xs">{other.id}</span>
                      </label>
                    ))}
                  </div>
                </fieldset>
              )}
              {bases.length > 0 && (
                <label className={label}>
                  {t('native.taskPlan.startsFrom')}
                  <select value={step.base} onChange={(event) => update(index, { base: event.target.value })} className={`${field} mt-1 w-auto`}>
                    <option value="source">{t('native.taskPlan.source')}</option>
                    {bases.map(base => <option key={base.id} value={base.id}>{t('native.taskPlan.stepResult', { id: base.id })}</option>)}
                  </select>
                </label>
              )}
            </li>
          );
        })}
      </ol>
      <div className="flex flex-wrap items-start gap-2">
        <button type="button" onClick={add} className="flex items-center gap-1.5 rounded-md px-2 py-1 text-sm text-text-secondary hover:bg-surface-hover [&>svg]:h-4 [&>svg]:w-4">
          <PlusIcon aria-hidden="true" />
          {t('native.taskPlan.add')}
        </button>
        <SaveAsTemplate plan={plan} />
      </div>
    </div>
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
