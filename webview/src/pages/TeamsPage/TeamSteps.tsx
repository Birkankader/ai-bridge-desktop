import { useMemo, useState } from 'react';
import { PlusIcon } from '@heroicons/react/24/outline';
import { TaskPlanStepsEditor, addStep, copyPlan, type PlanAgent } from '@/components/TaskPlanSteps';
import { useTranslation } from '@/i18n';
import { MessageType, parseTeamStepError, type NativeTaskPlan, type NativeTeamTemplate } from '@/shared';
import type { TeamTemplates } from './useTeamTemplates';
import { primaryButton, quietButton } from './styles';

/** The plan with nothing but one empty step, which is what Add steps starts a team from. */
const firstSteps = (): NativeTaskPlan => addStep({ goal: '', steps: [] });

/**
 * The steps of one team: edited as a draft in this component and saved with Save steps, never on a
 * keystroke, because a half-written plan would be refused by the core's check. A refusal that names a
 * step (the core prefixes it `[step <id>] `) is shown under that step, any other under the list.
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
  const dirty = useMemo(
    () => JSON.stringify(draft) !== JSON.stringify(template.plan ?? null),
    [draft, template.plan],
  );

  const edit = (next: NativeTaskPlan | null) => {
    setDraft(next);
    setRefusal(null);
    setSaved(false);
  };

  const save = async () => {
    const result = await teams.run(MessageType.UPDATE_NATIVE_TEAM_TEMPLATE, { ...template, plan: draft ?? undefined }, { ownError: true });
    if (result.error !== undefined) setRefusal(parseTeamStepError(result.error));
    else { setRefusal(null); setSaved(true); }
  };

  return (
    <section data-team-steps aria-labelledby="team-steps-heading" className="space-y-3">
      <h2 id="team-steps-heading" className="m-0 text-[1.0769rem] font-semibold text-text-primary">{t('editor.steps')}</h2>
      {draft === null ? (
        <div className="space-y-2">
          <p className="m-0 text-sm text-text-primary">{t('editor.noSteps')}</p>
          <p className="m-0 text-xs text-text-secondary">{t('editor.noStepsHint')}</p>
          <button type="button" onClick={() => edit(firstSteps())} className={`${quietButton} inline-flex items-center gap-1.5`}>
            <PlusIcon aria-hidden="true" className="h-4 w-4" />
            {t('editor.addSteps')}
          </button>
        </div>
      ) : (
        <>
          <p className="m-0 text-xs text-text-secondary">{t('editor.goalHint')}</p>
          <TaskPlanStepsEditor
            value={draft}
            onChange={edit}
            agents={agents}
            locks={false}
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
        <button type="button" disabled={!dirty || teams.busy} onClick={() => { void save(); }} className={primaryButton}>
          {t('editor.saveSteps')}
        </button>
        {saved && !dirty && <p role="status" className="m-0 text-xs text-text-secondary">{t('editor.stepsSaved')}</p>}
      </div>
    </section>
  );
}
