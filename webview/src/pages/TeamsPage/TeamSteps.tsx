import { useEffect, useMemo, useRef, useState } from 'react';
import { PlusIcon } from '@heroicons/react/24/outline';
import { TaskPlanStepsEditor, addStep, copyPlan, stepsOf, type PlanAgent } from '@/components/TaskPlanSteps';
import { useTranslation } from '@/i18n';
import { parseTeamStepError, type NativeTaskPlan, type NativeTeamTemplate } from '@/shared';
import type { TeamTemplates } from './useTeamTemplates';
import { Button } from '@/components/Button';

/** The plan with nothing but one step, which is what Add a step starts a team from: its first agent's, if it has one. */
const firstSteps = (agents: PlanAgent[]): NativeTaskPlan => addStep({ goal: '', steps: [] }, agents[0] ? { agent: agents[0].name } : {});

/** JSON with the keys of every object in order, so two plans with the same content compare equal. */
function canonical(value: unknown): string {
  return JSON.stringify(value ?? null, (_key, inner: unknown) => (
    inner && typeof inner === 'object' && !Array.isArray(inner)
      ? Object.fromEntries(Object.entries(inner).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
      : inner
  ));
}

/**
 * The steps of one team: the order its agents work in. Each step is an agent and what it waits for;
 * a title, instructions and the rest are optional, and the lead writes what is left empty for the
 * message the team is picked for. Edited as a draft in this component and saved with Save steps,
 * never on a keystroke. A refusal that names a step (the core prefixes it `[step <id>] `) is shown
 * under that step, any other under the list.
 */
export function TeamSteps({ template, agents, teams }: {
  template: NativeTeamTemplate;
  /** What the editor knows of each agent a step may be given: the team's own. */
  agents: PlanAgent[];
  teams: TeamTemplates;
}) {
  const { t } = useTranslation('teams');
  const [draft, setDraft] = useState<NativeTaskPlan | null>(template.plan ? copyPlan(template.plan) : null);
  const [refusal, setRefusal] = useState<{ stepId: string | null; message: string } | null>(null);
  const [saved, setSaved] = useState(false);
  const [saving, setSaving] = useState(false);
  // A goal is the lead's to write; one an older team saved stays editable.
  const [showGoal] = useState(() => !!template.plan?.goal.trim());
  const dirty = useMemo(
    () => canonical(draft) !== canonical(template.plan),
    [draft, template.plan],
  );

  // An agent taken off the team cannot stay on a step of the draft: the step goes back to the general
  // agent, and the draft differs from the saved steps until it is saved.
  const agentNames = agents.map(agent => agent.name).join('\n');
  const seenAgents = useRef(agentNames);
  useEffect(() => {
    if (seenAgents.current === agentNames) return;
    seenAgents.current = agentNames;
    const names = new Set(agentNames ? agentNames.split('\n') : []);
    setDraft(current => (current && current.steps.some(step => step.agent && !names.has(step.agent))
      ? { ...current, steps: current.steps.map(step => (step.agent && !names.has(step.agent) ? { ...step, agent: undefined } : step)) }
      : current));
  }, [agentNames]);

  const edit = (next: NativeTaskPlan | null) => {
    setDraft(next);
    setRefusal(null);
    setSaved(false);
  };

  const save = async () => {
    setSaving(true);
    const sent = draft;
    const result = await teams.update(template.id, { plan: draft ?? undefined }, { ownError: true });
    setSaving(false);
    if (result.error !== undefined) setRefusal(parseTeamStepError(result.error));
    else {
      // What the core kept (titles trimmed, read-only agents' steps read-only) is what is shown now.
      // Unless the draft was edited again while the save ran: those edits stay.
      const kept = result.template?.plan ? copyPlan(result.template.plan) : null;
      setDraft(current => (current === sent ? kept : current));
      setRefusal(null);
      setSaved(true);
    }
  };

  return (
    <section data-team-steps aria-labelledby="team-steps-heading" className="space-y-3">
      <h2 id="team-steps-heading" className="m-0 text-title font-semibold text-text-primary">{t('editor.steps')}</h2>
      {draft === null ? (
        <div className="space-y-2">
          <p className="m-0 text-sm text-text-primary">{t('editor.noSteps')}</p>
          <p className="m-0 text-xs text-text-secondary">{t('editor.noStepsHint')}</p>
          <div className="flex flex-wrap items-center gap-2">
            {agents.length > 0 && (
              <Button variant="line" data-team-steps-from-agents="" onClick={() => edit(stepsOf(agents.map(agent => agent.name), agents))}>
                <PlusIcon aria-hidden="true" className="h-4 w-4" />
                {t('editor.stepsFromAgents', { count: agents.length })}
              </Button>
            )}
            <Button variant={agents.length > 0 ? 'quiet' : 'line'} onClick={() => edit(firstSteps(agents))}>
              {agents.length === 0 && <PlusIcon aria-hidden="true" className="h-4 w-4" />}
              {t('editor.addSteps')}
            </Button>
          </div>
        </div>
      ) : (
        <>
          <p className="m-0 text-xs text-text-secondary">{t('editor.stepsHint')}</p>
          <TaskPlanStepsEditor
            value={draft}
            onChange={edit}
            agents={agents}
            simple
            showGoal={showGoal}
            locks={false}
            stepsLabel={false}
            stepErrors={refusal?.stepId ? { [refusal.stepId]: refusal.message } : undefined}
            actions={(
              <button
                type="button"
                onClick={() => edit(null)}
                className="rounded-md px-2 py-1 text-sm text-text-secondary hover:bg-surface-hover"
              >
                {t('editor.removeSteps')}
              </button>
            )}
          />
        </>
      )}
      {refusal && (refusal.stepId === null || !draft?.steps.some(step => step.id === refusal.stepId)) && (
        <p role="status" data-team-steps-error className="m-0 text-sm text-state-error-fg">{refusal.message}</p>
      )}
      <div className="flex flex-wrap items-center gap-3">
        <Button variant="primary" disabled={!dirty || saving} onClick={() => { void save(); }}>
          {t('editor.saveSteps')}
        </Button>
        {saved && !dirty && <p role="status" className="m-0 text-xs text-text-secondary">{t('editor.stepsSaved')}</p>}
      </div>
    </section>
  );
}
