import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import {
  MessageType,
  parseTeamStepError,
  type NativeAgent,
  type NativeAgentList,
  type NativeTeamTemplate,
  type NativeTeamTemplateList,
  type NativeTeamTemplateSaved,
} from '@/shared';

/** What a save, a create or a delete came to: the saved team (not for a delete), or why it failed. */
export interface TeamResult {
  template?: NativeTeamTemplate;
  error?: string;
}

/** Fields to change on a team: given, or worked out from the team as the save before left it. */
export type TeamPatch = Partial<NativeTeamTemplate> | ((current: NativeTeamTemplate) => Partial<NativeTeamTemplate>);

/**
 * The teams the core keeps (`~/.ai-bridge/native-team-templates.json`) and the agents that are on now,
 * with the calls that change them. One answer from the core replaces the whole list, so the page never
 * edits a copy of its own. A failed call is returned as well as kept in [error], and the list is read
 * again, so what the page shows goes back to what is saved.
 */
export function useTeamTemplates() {
  const { send, subscribe, isConnected } = useBridge();
  const [list, setList] = useState<NativeTeamTemplateList | null>(null);
  const [agents, setAgents] = useState<NativeAgent[]>([]);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  // The newest list, readable between renders: a queued save builds its payload from this when it runs.
  const listRef = useRef<NativeTeamTemplateList | null>(null);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const pending = useRef(0);
  // Bumped by every read and every answer, so an older read never replaces a newer list.
  const generation = useRef(0);
  // A change pushed while this page's own saves run is read once they are done, so a read cannot
  // land between two queued saves with a list older than the first one's answer.
  const pushedWhileBusy = useRef(false);

  const load = useCallback(async () => {
    const mine = ++generation.current;
    try {
      const [templates, known] = await Promise.all([
        send<NativeTeamTemplateList>(MessageType.GET_NATIVE_TEAM_TEMPLATES, {}),
        send<NativeAgentList>(MessageType.GET_NATIVE_AGENTS, {}),
      ]);
      if (mine !== generation.current) return;
      listRef.current = templates;
      setList(templates);
      setAgents(known.agents);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void load();
  }, [load, isConnected]);

  // Another window, a paired device or the agent editor changed the teams or the agents (a rename
  // follows into the teams): read both again.
  useEffect(() => {
    const reload = () => {
      if (pending.current > 0) pushedWhileBusy.current = true;
      else void load();
    };
    const offTeams = subscribe(MessageType.NATIVE_TEAM_TEMPLATES_UPDATED, reload);
    const offAgents = subscribe(MessageType.NATIVE_AGENTS_UPDATED, reload);
    return () => { offTeams(); offAgents(); };
  }, [subscribe, load]);

  /**
   * Sends one change. A caller that shows a refusal itself (the steps, under the step it names) passes
   * `ownError`: the refusal is then only returned, and the list is not read again, so what that caller
   * is editing stays as it is.
   */
  const run = useCallback(async (type: MessageType, payload: Record<string, unknown>, options?: { ownError?: boolean }): Promise<TeamResult> => {
    pending.current += 1;
    setBusy(true);
    setError('');
    try {
      const answer = await send<NativeTeamTemplateSaved | NativeTeamTemplateList>(type, payload);
      generation.current += 1;
      listRef.current = { ...listRef.current, templates: answer.templates };
      setList({ templates: answer.templates });
      return { template: 'template' in answer ? answer.template : undefined };
    } catch (caught) {
      const message = caught instanceof Error ? caught.message : String(caught);
      if (!options?.ownError) {
        // The core prefixes a refusal about one step with its id; outside the steps editor only the sentence is shown.
        setError(parseTeamStepError(message).message);
        await load();
      }
      return { error: message };
    } finally {
      pending.current -= 1;
      if (pending.current === 0) {
        setBusy(false);
        if (pushedWhileBusy.current) {
          pushedWhileBusy.current = false;
          void load();
        }
      }
    }
  }, [send, load]);

  /**
   * Changes some fields of one team. Saves go one after another, and each is built from the team as the
   * one before left it, so a name saved while the steps are being saved (or the other way round) does
   * not overwrite it with an older copy.
   */
  const update = useCallback((id: string, change: TeamPatch, options?: { ownError?: boolean }): Promise<TeamResult> => {
    const task = queue.current.then(() => {
      const current = listRef.current?.templates.find(template => template.id === id);
      if (!current) return { error: 'This team no longer exists.' } as TeamResult;
      const patch = typeof change === 'function' ? change(current) : change;
      const next: Record<string, unknown> = { ...current, ...patch };
      // A field a patch sets to undefined is taken off, not sent as null.
      for (const key of Object.keys(patch)) if (next[key] === undefined) delete next[key];
      return run(MessageType.UPDATE_NATIVE_TEAM_TEMPLATE, next, options);
    });
    queue.current = task.catch(() => undefined);
    return task;
  }, [run]);

  /** The names of the agents that are on and well-formed: a team can name only these. */
  const enabled = useMemo(
    () => agents.filter(agent => agent.enabled && !agent.problem).map(agent => agent.name),
    [agents],
  );

  return { list, agents, enabled, error, busy, isConnected, run, update, clearError: () => setError('') };
}

export type TeamTemplates = ReturnType<typeof useTeamTemplates>;
