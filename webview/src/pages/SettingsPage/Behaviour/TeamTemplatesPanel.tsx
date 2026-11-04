import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import {
  MessageType,
  type NativeAgentList,
  type NativeTeamTemplate,
  type NativeTeamTemplateList,
  type NativeTeamTemplateSaved,
} from '@/shared';
import { useTranslation } from '@/i18n';
import { SettingSection } from '../common';

/** Child agents at once, the most a template's number at once can be. */
const MOST_AT_ONCE = 8;

const field = 'w-full rounded-md border border-border-default bg-transparent px-2 py-1 text-sm text-text-primary focus:border-border-focus focus:outline-none';
const small = 'm-0 text-xs text-text-secondary';

interface RowProps {
  template: NativeTeamTemplate;
  /** The agents that are enabled now: a template can name only these. */
  enabled: string[];
  busy: boolean;
  onUpdate: (template: NativeTeamTemplate) => void;
  onDelete: () => void;
}

function TemplateRow({ template, enabled, busy, onUpdate, onDelete }: RowProps) {
  const { t } = useTranslation('settings');
  const [name, setName] = useState(template.name);
  const [description, setDescription] = useState(template.description);
  const update = (patch: Partial<NativeTeamTemplate>) => onUpdate({ ...template, ...patch });
  // An agent the template names that is off now stays listed, so it can be taken out.
  const agents = [...enabled, ...template.agents.filter(agent => !enabled.includes(agent))];
  const steps = template.plan?.steps.length ?? 0;
  return (
    <li data-team-template={template.id} className="space-y-2 py-3">
      <div className="flex flex-wrap items-end gap-2">
        <label className="min-w-0 flex-1 basis-48 text-xs font-medium text-text-secondary">
          {t('teams.name')}
          <input
            value={name}
            disabled={busy}
            onChange={(event) => setName(event.target.value)}
            onBlur={() => { if (name.trim() !== template.name) update({ name }); }}
            className={`${field} mt-1`}
          />
        </label>
        <button
          type="button"
          disabled={busy}
          onClick={onDelete}
          className="rounded-md px-2 py-1 text-sm text-state-error-fg hover:bg-surface-hover disabled:opacity-50"
        >
          {t('teams.delete')}
        </button>
      </div>
      <label className="block text-xs font-medium text-text-secondary">
        {t('teams.descriptionLabel')}
        <input
          value={description}
          disabled={busy}
          onChange={(event) => setDescription(event.target.value)}
          onBlur={() => { if (description.trim() !== template.description) update({ description }); }}
          className={`${field} mt-1`}
        />
      </label>
      <fieldset className="m-0 border-0 p-0">
        <legend className="text-xs font-medium text-text-secondary">{t('teams.agents')}</legend>
        {agents.length === 0
          ? <p className={small}>{t('teams.noAgents')}</p>
          : <div className="mt-1 flex flex-wrap gap-x-3 gap-y-1">
            {agents.map(agent => (
              <label key={agent} className="flex items-center gap-1.5 text-sm text-text-primary">
                <input
                  type="checkbox"
                  disabled={busy}
                  checked={template.agents.includes(agent)}
                  onChange={(event) => update({
                    agents: event.target.checked
                      ? [...template.agents, agent]
                      : template.agents.filter(other => other !== agent),
                  })}
                />
                <span dir="ltr" className="font-mono text-[0.8846rem]">{agent}</span>
                {!enabled.includes(agent) && <span className="text-xs text-state-warning-fg">{t('teams.agentOff')}</span>}
              </label>
            ))}
          </div>}
      </fieldset>
      <label className="flex flex-wrap items-center gap-2 text-xs font-medium text-text-secondary">
        {t('teams.parallel')}
        <select
          value={template.maxParallel ?? ''}
          disabled={busy}
          onChange={(event) => update({ maxParallel: event.target.value ? Number(event.target.value) : undefined })}
          className="rounded-md border border-border-default bg-surface-primary px-2 py-1 text-sm text-text-primary"
        >
          <option value="">{t('teams.parallelDefault')}</option>
          {Array.from({ length: MOST_AT_ONCE }, (_, index) => index + 1).map(count => (
            <option key={count} value={count}>{count}</option>
          ))}
        </select>
      </label>
      <div className="flex flex-wrap items-center gap-2">
        <p className={small}>{steps > 0 ? t('teams.skeleton', { count: steps }) : t('teams.noSkeleton')}</p>
        {steps > 0 && (
          <button
            type="button"
            disabled={busy}
            onClick={() => update({ plan: undefined })}
            className="rounded-md px-2 py-0.5 text-xs text-text-secondary hover:bg-surface-hover disabled:opacity-50"
          >
            {t('teams.removeSkeleton')}
          </button>
        )}
      </div>
    </li>
  );
}

/** A name no template has yet, for a template added here. */
function freeName(templates: NativeTeamTemplate[], base: string): string {
  const taken = new Set(templates.map(template => template.name.toLowerCase()));
  if (!taken.has(base.toLowerCase())) return base;
  let n = 2;
  while (taken.has(`${base} ${n}`.toLowerCase())) n += 1;
  return `${base} ${n}`;
}

/**
 * Team templates of the built-in agent: agents, how many tasks at once and an optional plan
 * skeleton, picked from the attach menu of a message. Global only, and a template grants nothing.
 */
export function TeamTemplatesPanel() {
  const { t } = useTranslation('settings');
  const { send, isConnected } = useBridge();
  const [list, setList] = useState<NativeTeamTemplateList | null>(null);
  const [enabled, setEnabled] = useState<string[]>([]);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const [templates, agents] = await Promise.all([
        send<NativeTeamTemplateList>(MessageType.GET_NATIVE_TEAM_TEMPLATES, {}),
        send<NativeAgentList>(MessageType.GET_NATIVE_AGENTS, {}),
      ]);
      setList(templates);
      setEnabled(agents.agents.filter(agent => agent.enabled && !agent.problem).map(agent => agent.name));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void load();
  }, [load, isConnected]);

  const run = async (type: MessageType, payload: Record<string, unknown>) => {
    setBusy(true);
    setError('');
    try {
      const answer = await send<NativeTeamTemplateSaved | NativeTeamTemplateList>(type, payload);
      setList({ templates: answer.templates });
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
      // What the row shows goes back to what is saved.
      await load();
    } finally {
      setBusy(false);
    }
  };

  const templates = list?.templates ?? [];
  return (
    <SettingSection title={t('teams.title')} description={t('teams.description')}>
      {list?.notice && <p role="status" className="pb-2 text-sm text-state-warning-fg">{list.notice}</p>}
      {error && <p role="alert" className="pb-2 text-sm text-state-error-fg">{error}</p>}
      {isConnected && list && (
        <>
          {templates.length === 0
            ? <p className="py-2 text-sm text-text-secondary">{t('teams.empty')}</p>
            : <ul className="m-0 list-none divide-y divide-border-default p-0">
              {templates.map(template => (
                <TemplateRow
                  key={`${template.id}:${template.updatedAt ?? ''}`}
                  template={template}
                  enabled={enabled}
                  busy={busy}
                  onUpdate={(next) => { void run(MessageType.UPDATE_NATIVE_TEAM_TEMPLATE, { ...next }); }}
                  onDelete={() => { void run(MessageType.DELETE_NATIVE_TEAM_TEMPLATE, { id: template.id }); }}
                />
              ))}
            </ul>}
          <button
            type="button"
            disabled={busy}
            onClick={() => { void run(MessageType.CREATE_NATIVE_TEAM_TEMPLATE, { name: freeName(templates, t('teams.newName')), agents: [] }); }}
            className="mt-2 rounded-md border border-border-default px-3 py-1 text-sm text-text-primary hover:bg-surface-hover disabled:opacity-50"
          >
            {t('teams.add')}
          </button>
        </>
      )}
    </SettingSection>
  );
}
