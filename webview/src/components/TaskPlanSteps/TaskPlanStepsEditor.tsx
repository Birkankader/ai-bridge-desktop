import { useState, type ReactNode } from 'react';
import { ArrowDownIcon, ArrowUpIcon, ChevronRightIcon, LockClosedIcon, LockOpenIcon, PlusIcon, TrashIcon } from '@heroicons/react/24/outline';
import { AgentMark } from '@/components/Identity';
import { useTranslation } from '@/i18n';
import type { NativeTaskPlan, NativeTaskPlanStep } from '@/shared';
import { addStep, moveStep, removeStep, stepLabel, toggleDependency, updateStep, type PlanAgent } from './planEdit';
import { Select } from '@/components/Select';

const field = 'w-full rounded-[7px] border border-border-default bg-transparent px-2.5 py-1.5 text-body-sm text-text-primary focus:border-border-focus focus:outline-none';
const label = 'block text-xs font-medium text-text-secondary';
const iconButton = 'grid h-7 w-7 shrink-0 place-items-center rounded-md text-text-secondary hover:bg-surface-hover disabled:opacity-40 [&>svg]:h-4 [&>svg]:w-4';

/** The ids of the steps that wait for `id`, directly or through other steps. */
function stepsWaitingFor(plan: NativeTaskPlan, id: string): Set<string> {
  const found = new Set<string>();
  const queue = [id];
  while (queue.length > 0) {
    const current = queue.pop()!;
    for (const other of plan.steps) {
      if (other.depends_on.includes(current) && !found.has(other.id)) {
        found.add(other.id);
        queue.push(other.id);
      }
    }
  }
  return found;
}

/**
 * Whether a step holds something the user wrote beyond its agent, title and order: the simple editor
 * opens its Details at first then. What it starts from is left out, since waiting sets it by itself.
 */
function hasDetails(step: NativeTaskPlanStep, agents: PlanAgent[]): boolean {
  const agentReadOnly = !!agents.find(agent => agent.name === step.agent)?.readOnly;
  return step.prompt.trim() !== '' || step.context.trim() !== '' || step.scope.length > 0
    || (step.read_only && !agentReadOnly);
}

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
        className={`${field} mt-1 resize-none font-mono text-caption`}
      />
    </label>
  );
}

export interface TaskPlanStepsEditorProps {
  /** The plan being edited; the editor keeps no copy of it. */
  value: NativeTaskPlan;
  /** Called with the whole next plan after every edit. */
  onChange: (next: NativeTaskPlan) => void;
  /** The agents a step may be given, besides the general agent. */
  agents: PlanAgent[];
  /** Show the goal field. Default true. */
  showGoal?: boolean;
  /** Show the "at once" field, bounded by this limit. Absent: not shown. */
  parallelLimit?: number;
  /** Show the lock toggle of each step. Default true. */
  locks?: boolean;
  /** Show the files-to-keep-to field of each step. Default true. */
  scope?: boolean;
  /** Show "starts from" for steps that wait for a writing step. Default true. */
  base?: boolean;
  /** Show the "Steps" label above the list. Default true; a page with its own heading turns it off. */
  stepsLabel?: boolean;
  /**
   * A team template's steps: each step is its agent and what it waits for, numbered; the title and
   * everything else are optional, and the instructions, read-only, files and starting point fold
   * under Details until one of them is written. A new step takes the next agent no step has yet,
   * and waiting for one writing step starts from its result.
   */
  simple?: boolean;
  /** Placed beside the Add step button. */
  actions?: ReactNode;
  /** A sentence to show under a step, by step id (a refused save that names the step). */
  stepErrors?: Record<string, string>;
}

/**
 * The fields of a task plan's steps: goal, number at once, and per step the title, agent, instructions,
 * read-only, files, what it waits for and what it starts from, with add, delete and reorder. Controlled:
 * it holds no plan of its own, so the plan card and a team template editor each own theirs.
 */
export function TaskPlanStepsEditor({
  value: plan, onChange, agents, showGoal = true, parallelLimit, locks = true, scope = true, base = true, stepsLabel = true, simple = false, actions, stepErrors,
}: TaskPlanStepsEditorProps) {
  const { t } = useTranslation('chat');
  const limit = parallelLimit === undefined ? undefined : Math.max(1, parallelLimit);
  const general = t('native.taskPlan.generalAgent');
  // The simple editor's open Details, by step id: open at first where something is written there.
  const [opened, setOpened] = useState<ReadonlySet<string>>(() => new Set(plan.steps.filter(step => hasDetails(step, agents)).map(step => step.id)));
  const toggleDetails = (id: string) => setOpened(current => {
    const next = new Set(current);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    return next;
  });
  const numberOf = (id: string) => plan.steps.findIndex(step => step.id === id) + 1;

  const add = () => {
    if (!simple) {
      onChange(addStep(plan));
      return;
    }
    // The next agent of the team that no step has yet; the general agent once every one has a step.
    const unused = agents.find(agent => !plan.steps.some(step => step.agent === agent.name));
    onChange(addStep(plan, unused ? { agent: unused.name } : {}));
  };

  return (
    <div data-task-plan className="space-y-3">
      {showGoal && (
        <label className={label}>
          {t('native.taskPlan.goal')}
          <input
            value={plan.goal}
            placeholder={simple ? t('native.taskPlan.goalOptional') : undefined}
            onChange={(event) => onChange({ ...plan, goal: event.target.value })}
            className={`${field} mt-1`}
          />
        </label>
      )}
      {limit !== undefined && (
        <label className={`${label} flex items-center gap-2`}>
          {t('native.taskPlan.parallel')}
          <input
            type="number"
            min={1}
            max={limit}
            value={plan.max_parallel ?? limit}
            onChange={(event) => {
              const next = Number(event.target.value);
              onChange({ ...plan, max_parallel: Number.isFinite(next) ? next : undefined });
            }}
            className={`${field} w-16`}
          />
          <span className="font-normal">{t('native.taskPlan.parallelHint', { limit })}</span>
        </label>
      )}
      {stepsLabel && <h3 className="m-0 text-sm font-semibold text-text-primary">{t('native.taskPlan.steps')}</h3>}
      <ol className="m-0 list-none space-y-2.5 p-0">
        {plan.steps.map((step, index) => {
          const agent = agents.find(candidate => candidate.name === step.agent);
          // Not the step itself, nor one that already waits for this step, directly or through others:
          // waiting for it would make a loop. A dependency already set stays, so it can be unticked.
          const downstream = stepsWaitingFor(plan, step.id);
          const others = plan.steps.filter(other => other.id !== step.id && (step.depends_on.includes(other.id) || !downstream.has(other.id)));
          const bases = plan.steps.filter(other => step.depends_on.includes(other.id) && !other.read_only);
          const update = (patch: Partial<NativeTaskPlanStep>) => onChange(updateStep(plan, index, patch));
          // The simple editor names a step by its number, the id stays on it as a tooltip.
          const name = simple ? String(index + 1) : step.id;

          const agentPicker = (
            // A select draws no marks in its options: the chosen agent's mark sits beside it.
            <span className={simple ? 'flex shrink-0 items-center gap-1.5' : 'mt-1 flex items-center gap-1.5'}>
              {agent && (agent.color !== undefined || agent.icon !== undefined)
                ? <AgentMark name={agent.name} color={agent.color ?? null} icon={agent.icon ?? null} />
                : <AgentMark name={step.agent} />}
              <Select
                ariaLabel={simple ? t('native.taskPlan.stepAgent', { id: name }) : t('native.taskPlan.agent')}
                value={step.agent ?? ''}
                onChange={(value) => update({ agent: value || undefined })}
                options={[
                  { value: '', label: general },
                  ...agents.map(candidate => ({ value: candidate.name, label: candidate.name, title: candidate.description })),
                ]}
              />
            </span>
          );
          const reorder = (
            <>
              <button type="button" className={iconButton} disabled={index === 0} onClick={() => onChange(moveStep(plan, index, -1))} aria-label={t('native.taskPlan.moveUp', { id: name })}>
                <ArrowUpIcon />
              </button>
              <button type="button" className={iconButton} disabled={index === plan.steps.length - 1} onClick={() => onChange(moveStep(plan, index, 1))} aria-label={t('native.taskPlan.moveDown', { id: name })}>
                <ArrowDownIcon />
              </button>
            </>
          );
          const removeButton = (
            <button type="button" className={iconButton} onClick={() => onChange(removeStep(plan, index))} aria-label={t('native.taskPlan.remove', { id: name })}>
              <TrashIcon />
            </button>
          );
          const readOnlyBox = (
            <label className={`${label} flex items-center gap-1.5 ${simple ? '' : 'pb-1.5'}`}>
              <input
                type="checkbox"
                checked={step.read_only || !!agent?.readOnly}
                disabled={!!agent?.readOnly}
                onChange={(event) => update({ read_only: event.target.checked })}
              />
              {t('native.taskPlan.readOnly')}
            </label>
          );
          const instructions = (
            <label className={label}>
              {t('native.taskPlan.instructions')}
              <textarea
                rows={3}
                value={step.prompt}
                placeholder={simple
                  ? agent?.description
                    ? t('native.taskPlan.promptFromAgent', { description: agent.description })
                    : t('native.taskPlan.promptOptional')
                  : undefined}
                onChange={(event) => update({ prompt: event.target.value })}
                className={`${field} mt-1 resize-y`}
              />
            </label>
          );
          const waitsFor = others.length > 0 && (
            <fieldset className="m-0 border-0 p-0">
              <legend className={label}>{t('native.taskPlan.waitsFor')}</legend>
              <div className="mt-1 flex flex-wrap gap-x-3 gap-y-1">
                {others.map(other => (
                  <label key={other.id} title={simple ? other.id : undefined} className="flex items-center gap-1 text-label text-text-primary">
                    <input
                      type="checkbox"
                      checked={step.depends_on.includes(other.id)}
                      onChange={() => onChange(toggleDependency(plan, index, other.id, simple ? agents : undefined))}
                    />
                    {simple
                      ? <span>{`${numberOf(other.id)}. ${stepLabel(other, general)}`}</span>
                      : <span dir="ltr" className="font-mono text-xs">{other.id}</span>}
                  </label>
                ))}
              </div>
            </fieldset>
          );
          const startsFrom = base && bases.length > 0 && (
            <label className={label}>
              {t('native.taskPlan.startsFrom')}
              <Select
                ariaLabel={t('native.taskPlan.startsFrom')}
                value={step.base}
                onChange={(value) => update({ base: value })}
                className="mt-1"
                options={[
                  { value: 'source', label: t('native.taskPlan.source') },
                  ...bases.map(other => ({
                    value: other.id,
                    label: t('native.taskPlan.stepResult', { id: simple ? `${numberOf(other.id)}. ${stepLabel(other, general)}` : other.id }),
                  })),
                ]}
              />
            </label>
          );
          const error = stepErrors?.[step.id] && (
            <p role="status" data-plan-step-error={step.id} className="m-0 text-label text-state-error-fg">{stepErrors[step.id]}</p>
          );

          if (simple) {
            const open = opened.has(step.id);
            const detailsId = `plan-step-details-${step.id}`;
            return (
              <li key={step.id} data-plan-step={step.id} className="space-y-2 rounded-[10px] border border-border-subtle p-2.5">
                <div className="flex flex-wrap items-center gap-1.5">
                  <span title={step.id} className="grid h-6 min-w-6 shrink-0 place-items-center rounded-full bg-surface-hover px-1.5 text-xs font-semibold text-text-secondary">{index + 1}</span>
                  {agentPicker}
                  <input
                    aria-label={t('native.taskPlan.stepTitle', { id: name })}
                    value={step.title}
                    placeholder={t('native.taskPlan.titleOptional')}
                    onChange={(event) => update({ title: event.target.value })}
                    className={`${field} min-w-[8rem] flex-1`}
                  />
                  {reorder}
                  {removeButton}
                </div>
                {waitsFor}
                <button
                  type="button"
                  aria-expanded={open}
                  aria-controls={open ? detailsId : undefined}
                  data-plan-step-details={step.id}
                  onClick={() => toggleDetails(step.id)}
                  className="flex items-center gap-1 rounded-md px-1 py-0.5 text-xs text-text-secondary hover:bg-surface-hover"
                >
                  <ChevronRightIcon aria-hidden="true" className={`h-3.5 w-3.5 transition-transform rtl:-scale-x-100 ${open ? 'rotate-90' : ''}`} />
                  {t('native.taskPlan.details')}
                </button>
                {open && (
                  <div id={detailsId} className="space-y-2 ps-5">
                    {instructions}
                    {readOnlyBox}
                    {scope && <ScopeField id={step.id} scope={step.scope} onChange={(next) => update({ scope: next })} />}
                    {startsFrom}
                  </div>
                )}
                {error}
              </li>
            );
          }

          return (
            <li key={step.id} data-plan-step={step.id} className="space-y-2 rounded-[10px] border border-border-subtle p-2.5">
              <div className="flex items-center gap-1.5">
                <span dir="ltr" className="shrink-0 rounded bg-surface-hover px-1.5 py-0.5 font-mono text-xs text-text-secondary">{step.id}</span>
                <input
                  aria-label={t('native.taskPlan.stepTitle', { id: step.id })}
                  value={step.title}
                  onChange={(event) => update({ title: event.target.value })}
                  className={`${field} min-w-0 flex-1`}
                />
                {reorder}
                {locks && (
                  <button
                    type="button"
                    className={`${iconButton} ${step.locked ? 'text-state-pending-fg' : ''}`}
                    aria-pressed={step.locked}
                    onClick={() => update({ locked: !step.locked })}
                    aria-label={t(step.locked ? 'native.taskPlan.unlock' : 'native.taskPlan.lock', { id: step.id })}
                  >
                    {step.locked ? <LockClosedIcon /> : <LockOpenIcon />}
                  </button>
                )}
                {removeButton}
              </div>
              <div className="flex flex-wrap items-end gap-3">
                <label className={label}>
                  {t('native.taskPlan.agent')}
                  {agentPicker}
                </label>
                {readOnlyBox}
              </div>
              {instructions}
              {scope && <ScopeField id={step.id} scope={step.scope} onChange={(next) => update({ scope: next })} />}
              {waitsFor}
              {startsFrom}
              {error}
            </li>
          );
        })}
      </ol>
      <div className="flex flex-wrap items-start gap-2">
        <button type="button" onClick={add} className="flex items-center gap-1.5 rounded-md px-2 py-1 text-sm text-text-secondary hover:bg-surface-hover [&>svg]:h-4 [&>svg]:w-4">
          <PlusIcon aria-hidden="true" />
          {t('native.taskPlan.add')}
        </button>
        {actions}
      </div>
    </div>
  );
}
