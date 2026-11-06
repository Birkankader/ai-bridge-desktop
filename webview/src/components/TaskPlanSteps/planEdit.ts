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

export function addStep(plan: NativeTaskPlan): NativeTaskPlan {
  const next = copyPlan(plan);
  next.steps.push({ id: freeId(next.steps), title: '', prompt: '', context: '', scope: [], read_only: false, depends_on: [], base: 'source', locked: false });
  return next;
}

export function toggleDependency(plan: NativeTaskPlan, index: number, id: string): NativeTaskPlan {
  const next = copyPlan(plan);
  const step = next.steps[index];
  const waiting = step.depends_on.includes(id);
  step.depends_on = waiting ? step.depends_on.filter(other => other !== id) : [...step.depends_on, id];
  if (waiting && step.base === id) step.base = 'source';
  return next;
}
