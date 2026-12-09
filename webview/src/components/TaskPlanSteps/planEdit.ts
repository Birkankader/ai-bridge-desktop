import type { IdentityColor, IdentityIcon, NativeTaskPlan, NativeTaskPlanStep } from '@/shared';

/** A plan editor's agents: the names a step may be given, besides the general agent. */
export interface PlanAgent {
  name: string;
  description?: string;
  readOnly?: boolean;
  /**
   * The agent's look when the caller has its list at hand (null for none). Both left out, the mark
   * reads the window's agent list.
   */
  color?: IdentityColor | null;
  icon?: IdentityIcon | null;
}

export const copyPlan = (plan: NativeTaskPlan): NativeTaskPlan => JSON.parse(JSON.stringify(plan)) as NativeTaskPlan;

/** The first `step-N` id no step uses. */
export function freeId(steps: NativeTaskPlanStep[]): string {
  const taken = new Set(steps.map(step => step.id));
  let n = steps.length + 1;
  while (taken.has(`step-${n}`)) n += 1;
  return `step-${n}`;
}

export function updateStep(plan: NativeTaskPlan, index: number, patch: Partial<NativeTaskPlanStep>): NativeTaskPlan {
  const next = copyPlan(plan);
  next.steps[index] = { ...next.steps[index], ...patch };
  return next;
}

export function moveStep(plan: NativeTaskPlan, index: number, by: number): NativeTaskPlan {
  const next = copyPlan(plan);
  const [step] = next.steps.splice(index, 1);
  next.steps.splice(index + by, 0, step);
  return next;
}

/** A deleted step is no longer waited for or started from. */
export function removeStep(plan: NativeTaskPlan, index: number): NativeTaskPlan {
  const next = copyPlan(plan);
  const [gone] = next.steps.splice(index, 1);
  next.steps = next.steps.map(step => ({
    ...step,
    depends_on: step.depends_on.filter(id => id !== gone.id),
    base: step.base === gone.id ? 'source' : step.base,
  }));
  return next;
}

/** A new step at the end, empty unless [init] gives it fields (an agent, what it waits for). */
export function addStep(plan: NativeTaskPlan, init: Partial<NativeTaskPlanStep> = {}): NativeTaskPlan {
  const next = copyPlan(plan);
  next.steps.push({ id: freeId(next.steps), title: '', prompt: '', context: '', scope: [], read_only: false, depends_on: [], base: 'source', locked: false, ...init });
  return next;
}

/** Whether a step saves changes others can start from: not one that only reads, by itself or by its agent. */
export function isWriting(step: NativeTaskPlanStep, agents: PlanAgent[]): boolean {
  return !step.read_only && !agents.find(agent => agent.name === step.agent)?.readOnly;
}

/**
 * Ticks or unticks that the step at [index] waits for [id]. With [agents], a step that comes to wait
 * for exactly one writing step, and still starts from the project, starts from that step's result,
 * as a model's plan that leaves its base out does: a reviewer after a writer reviews what it wrote.
 */
export function toggleDependency(plan: NativeTaskPlan, index: number, id: string, agents?: PlanAgent[]): NativeTaskPlan {
  const next = copyPlan(plan);
  const step = next.steps[index];
  const waiting = step.depends_on.includes(id);
  step.depends_on = waiting ? step.depends_on.filter(other => other !== id) : [...step.depends_on, id];
  if (waiting && step.base === id) step.base = 'source';
  if (!waiting && agents && step.base === 'source') {
    const writers = next.steps.filter(other => step.depends_on.includes(other.id) && isWriting(other, agents));
    if (writers.length === 1 && writers[0].id === id) step.base = id;
  }
  return next;
}

/**
 * One step for each agent, in the order given, each waiting for the one before and starting from its
 * result when that one writes. What a team's steps start from when the user lets its agents set the order.
 */
export function stepsOf(names: string[], agents: PlanAgent[]): NativeTaskPlan {
  let plan: NativeTaskPlan = { goal: '', steps: [] };
  for (const name of names) {
    const before = plan.steps[plan.steps.length - 1];
    plan = addStep(plan, {
      agent: name,
      depends_on: before ? [before.id] : [],
      base: before && isWriting(before, agents) ? before.id : 'source',
    });
  }
  return plan;
}

/** What a step is called where it is listed: its title, else its agent, else [general]. */
export function stepLabel(step: Pick<NativeTaskPlanStep, 'title' | 'agent'>, general: string): string {
  return step.title.trim() || step.agent || general;
}
