import { useEffect, useRef, useState } from 'react';
import { ArrowLeftIcon } from '@heroicons/react/24/outline';
import { AgentMark, AppearancePicker, type Appearance } from '@/components/Identity';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';
import type { NativeTeamTemplate } from '@/shared';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { TeamSteps } from './TeamSteps';
import { MOST_AT_ONCE } from './teamNames';
import type { TeamPatch, TeamTemplates } from './useTeamTemplates';
import { field, fieldLabel } from './styles';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';

/** The number of tasks Settings lets work at once, the default the page names when a team sets none. */
function useSettingsAtOnce(): number {
  const stored = useSettingsOrNull()?.settings[SettingKey.NATIVE_CHILD_CONCURRENCY];
  const fallback = DEFAULT_SETTINGS[SettingKey.NATIVE_CHILD_CONCURRENCY];
  return typeof stored === 'number' && Number.isInteger(stored) && stored >= 1 && stored <= MOST_AT_ONCE ? stored : fallback;
}

/** How long the Appearance row waits after a pick before it saves, so arrowing through it saves once. */
const LOOK_SAVE_DELAY_MS = 350;

/**
 * One team: name and description (saved when the field is left), its look (saved a moment after it
 * is picked), the agents, how many tasks work at once (saved when picked) and the steps (saved with
 * Save steps). A change the core refuses is shown under the form and the field goes back to what is
 * saved.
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
  const savedLook: Appearance = { color: template.color ?? null, icon: template.icon ?? null };
  const [look, setLook] = useState<Appearance>(savedLook);
  const lookTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  // The pick that waits to be saved, if any.
  const waitingLook = useRef<Appearance | null>(null);
  const update = async (patch: TeamPatch) => {
    const result = await teams.update(template.id, patch);
    // Back to what is saved when the core did not take it.
    if (result.error !== undefined) {
      setName(template.name);
      setDescription(template.description);
      setLook({ color: template.color ?? null, icon: template.icon ?? null });
    }
  };

  // A pick is shown at once and saved when the picking stops; none (Default) takes the key off.
  const pickLook = (next: Appearance) => {
    setLook(next);
    waitingLook.current = next;
    if (lookTimer.current) clearTimeout(lookTimer.current);
    lookTimer.current = setTimeout(() => {
      waitingLook.current = null;
      void update({ color: next.color ?? undefined, icon: next.icon ?? undefined });
    }, LOOK_SAVE_DELAY_MS);
  };
  // A look saved elsewhere (another window) is shown, unless a pick here still waits.
  useEffect(() => {
    if (!waitingLook.current) setLook({ color: template.color ?? null, icon: template.icon ?? null });
  }, [template.color, template.icon]);
  // Leaving the editor saves a pick that is still waiting.
  const saveLook = useRef(teams.update);
  saveLook.current = teams.update;
  useEffect(() => () => {
    clearTimeout(lookTimer.current);
    const next = waitingLook.current;
    if (next) void saveLook.current(template.id, { color: next.color ?? undefined, icon: next.icon ?? undefined });
  }, [template.id]);

  // An agent the team names that is off now stays listed, so it can be taken out.
  const listed = [...enabled, ...template.agents.filter(agent => !enabled.includes(agent))];
  const stepAgents = template.agents.map(agent => {
    const info = known.find(candidate => candidate.name === agent);
    return { name: agent, description: info?.description, readOnly: info?.readOnly, color: info?.color ?? null, icon: info?.icon ?? null };
  });

  return (
    <div data-team-editor={template.id} className="space-y-5">
      <Button variant="line" onClick={onBack}>
        <ArrowLeftIcon aria-hidden="true" className="h-4 w-4 rtl:-scale-x-100" />
        {t('editor.back')}
      </Button>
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
      <AppearancePicker kind="team" defaultKey={template.id} value={look} onChange={pickLook} />
      <fieldset className="m-0 border-0 p-0">
        <legend className={fieldLabel}>{t('editor.agents')}</legend>
        {listed.length === 0
          ? <p className="m-0 mt-1 text-xs text-text-secondary">{t('editor.noAgents')}</p>
          : <div className="mt-1 flex flex-wrap gap-x-4 gap-y-1.5">
            {listed.map(agent => {
              const info = known.find(candidate => candidate.name === agent);
              return (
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
                <AgentMark name={agent} color={info?.color ?? null} icon={info?.icon ?? null} />
                <span dir="ltr" title={agent} className="truncate text-label">{agent}</span>
                {!enabled.includes(agent) && <span className="shrink-0 text-xs text-state-warning-fg">{t('editor.agentOff')}</span>}
              </label>
              );
            })}
          </div>}
        <p className="m-0 mt-1.5 text-xs text-text-secondary">{t('editor.generalAlways')}</p>
      </fieldset>
      <label className={`${fieldLabel} flex flex-wrap items-center gap-2`}>
        {t('editor.parallel')}
        <Select
          ariaLabel={t('editor.parallel')}
          value={template.maxParallel === undefined ? '' : String(template.maxParallel)}
          onChange={(value) => { void update({ maxParallel: value ? Number(value) : undefined }); }}
          searchable={false}
          options={[
            { value: '', label: t('editor.parallelDefault', { count: atOnce }) },
            ...Array.from({ length: MOST_AT_ONCE }, (_, index) => index + 1).map(count => ({ value: String(count), label: String(count) })),
          ]}
        />
      </label>
      <TeamSteps key={template.id} template={template} agents={stepAgents} teams={teams} />
    </div>
  );
}
