import { useState } from 'react';
import { ArrowLeftIcon } from '@heroicons/react/24/outline';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';
import type { NativeTeamTemplate } from '@/shared';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { TeamSteps } from './TeamSteps';
import { MOST_AT_ONCE } from './teamNames';
import type { TeamPatch, TeamTemplates } from './useTeamTemplates';
import { field, fieldLabel, quietButton } from './styles';

/** The number of tasks Settings lets work at once, the default the page names when a team sets none. */
function useSettingsAtOnce(): number {
  const stored = useSettingsOrNull()?.settings[SettingKey.NATIVE_CHILD_CONCURRENCY];
  const fallback = DEFAULT_SETTINGS[SettingKey.NATIVE_CHILD_CONCURRENCY];
  return typeof stored === 'number' && Number.isInteger(stored) && stored >= 1 && stored <= MOST_AT_ONCE ? stored : fallback;
}

/**
 * One team: name and description (saved when the field is left), the agents, how many tasks work at
 * once (saved when picked) and the steps (saved with Save steps). A change the core refuses is shown
 * under the form and the field goes back to what is saved.
 */
export function TeamEditor({ template, teams, onBack }: {
  template: NativeTeamTemplate;
  teams: TeamTemplates;
  onBack: () => void;
}) {
  const { t } = useTranslation('teams');
  const { enabled, agents: known } = teams;
  const atOnce = useSettingsAtOnce();
  const [name, setName] = useState(template.name);
  const [description, setDescription] = useState(template.description);
  const update = async (patch: TeamPatch) => {
    const result = await teams.update(template.id, patch);
    // Back to what is saved when the core did not take it.
    if (result.error !== undefined) {
      setName(template.name);
      setDescription(template.description);
    }
  };

  // An agent the team names that is off now stays listed, so it can be taken out.
  const listed = [...enabled, ...template.agents.filter(agent => !enabled.includes(agent))];
  const stepAgents = template.agents.map(agent => {
    const info = known.find(candidate => candidate.name === agent);
    return { name: agent, description: info?.description, readOnly: info?.readOnly };
  });

  return (
    <div data-team-editor={template.id} className="space-y-5">
      <button type="button" onClick={onBack} className={`${quietButton} inline-flex items-center gap-1.5`}>
        <ArrowLeftIcon aria-hidden="true" className="h-4 w-4 rtl:-scale-x-100" />
        {t('editor.back')}
      </button>
      <div className="space-y-3">
        <label className={fieldLabel}>
          {t('editor.name')}
          <input
            value={name}
            title={name}
            onChange={(event) => setName(event.target.value)}
            onBlur={() => { if (name.trim() !== template.name) void update({ name }); }}
            className={`${field} mt-1`}
          />
        </label>
        <label className={fieldLabel}>
          {t('editor.description')}
          <textarea
            rows={2}
            value={description}
            onChange={(event) => setDescription(event.target.value)}
            onBlur={() => { if (description.trim() !== template.description) void update({ description }); }}
            className={`${field} mt-1 resize-y`}
          />
        </label>
      </div>
      <fieldset className="m-0 border-0 p-0">
        <legend className={fieldLabel}>{t('editor.agents')}</legend>
        {listed.length === 0
          ? <p className="m-0 mt-1 text-xs text-text-secondary">{t('editor.noAgents')}</p>
          : <div className="mt-1 flex flex-wrap gap-x-4 gap-y-1.5">
            {listed.map(agent => (
              <label key={agent} className="flex min-w-0 items-center gap-1.5 text-sm text-text-primary">
                <input
                  type="checkbox"
                  checked={template.agents.includes(agent)}
                  onChange={(event) => {
                    // Read now: the box goes back to what is saved before the queued save runs.
                    const checked = event.target.checked;
                    void update(current => ({
                      agents: checked
                        ? [...current.agents.filter(other => other !== agent), agent]
                        : current.agents.filter(other => other !== agent),
                    }));
                  }}
                />
                <span dir="ltr" title={agent} className="truncate font-mono text-[0.8846rem]">{agent}</span>
                {!enabled.includes(agent) && <span className="shrink-0 text-xs text-state-warning-fg">{t('editor.agentOff')}</span>}
              </label>
            ))}
          </div>}
        <p className="m-0 mt-1.5 text-xs text-text-secondary">{t('editor.generalAlways')}</p>
      </fieldset>
      <label className={`${fieldLabel} flex flex-wrap items-center gap-2`}>
        {t('editor.parallel')}
        <select
          value={template.maxParallel ?? ''}
          onChange={(event) => { void update({ maxParallel: event.target.value ? Number(event.target.value) : undefined }); }}
          className={`${field} w-auto`}
        >
          <option value="">{t('editor.parallelDefault', { count: atOnce })}</option>
          {Array.from({ length: MOST_AT_ONCE }, (_, index) => index + 1).map(count => (
            <option key={count} value={count}>{count}</option>
          ))}
        </select>
      </label>
      <TeamSteps key={template.id} template={template} agents={stepAgents} teams={teams} />
    </div>
  );
}
