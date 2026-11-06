import { useCallback, useEffect, useMemo, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import {
  MessageType,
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

/**
 * The teams the core keeps (`~/.ai-bridge/native-team-templates.json`) and the agents that are on now,
 * with the calls that change them. One answer from the core replaces the whole list, so the page never
 * edits a copy of its own. A failed call is returned as well as kept in [error], and the list is read
 * again, so what the page shows goes back to what is saved.
 */
export function useTeamTemplates() {
  const { send, isConnected } = useBridge();
  const [list, setList] = useState<NativeTeamTemplateList | null>(null);
  const [agents, setAgents] = useState<NativeAgent[]>([]);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const [templates, known] = await Promise.all([
        send<NativeTeamTemplateList>(MessageType.GET_NATIVE_TEAM_TEMPLATES, {}),
        send<NativeAgentList>(MessageType.GET_NATIVE_AGENTS, {}),
      ]);
      setList(templates);
      setAgents(known.agents);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void load();
  }, [load, isConnected]);

  /**
   * Sends one change. A caller that shows a refusal itself (the steps, under the step it names) passes
   * `ownError`: the refusal is then only returned, and the list is not read again, so what that caller
   * is editing stays as it is.
   */
  const run = useCallback(async (type: MessageType, payload: Record<string, unknown>, options?: { ownError?: boolean }): Promise<TeamResult> => {
    setBusy(true);
    setError('');
    try {
      const answer = await send<NativeTeamTemplateSaved | NativeTeamTemplateList>(type, payload);
      setList({ templates: answer.templates });
      return { template: 'template' in answer ? answer.template : undefined };
    } catch (caught) {
      const message = caught instanceof Error ? caught.message : String(caught);
      if (!options?.ownError) {
        setError(message);
        await load();
      }
      return { error: message };
    } finally {
      setBusy(false);
    }
  }, [send, load]);

  /** The names of the agents that are on and well-formed: a team can name only these. */
  const enabled = useMemo(
    () => agents.filter(agent => agent.enabled && !agent.problem).map(agent => agent.name),
    [agents],
  );

  return { list, agents, enabled, error, busy, isConnected, run, clearError: () => setError('') };
}

export type TeamTemplates = ReturnType<typeof useTeamTemplates>;
