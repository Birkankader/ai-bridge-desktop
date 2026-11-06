import { useCallback, useEffect, useRef, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeAgentList, type NativeTeamTemplate, type NativeTeamTemplateList } from '@/shared';

const messageOf = (caught: unknown) => (caught instanceof Error ? caught.message : String(caught));

/**
 * The agents the core lists (the user's files, the plugins' and the app's) and the team templates,
 * so a card can say which teams use an agent. Read again when another window, a paired device or an
 * editor changes either; an answer that carries the list (a save, a toggle) replaces it at once.
 */
export function useAgents() {
  const { send, subscribe, isConnected } = useBridge();
  const [list, setList] = useState<NativeAgentList | null>(null);
  const [teams, setTeams] = useState<NativeTeamTemplate[]>([]);
  const [error, setError] = useState('');
  const [toggling, setToggling] = useState<string | null>(null);
  // Bumped by every read and every answer, so an older read never replaces a newer list.
  const generation = useRef(0);

  const load = useCallback(async () => {
    const mine = ++generation.current;
    const [agents, templates] = await Promise.allSettled([
      send<NativeAgentList>(MessageType.GET_NATIVE_AGENTS, {}),
      send<NativeTeamTemplateList>(MessageType.GET_NATIVE_TEAM_TEMPLATES, {}),
    ]);
    if (mine !== generation.current) return;
    if (agents.status === 'fulfilled') {
      setList(agents.value);
      setError('');
    } else {
      setError(messageOf(agents.reason));
    }
    // The teams only add "used by"; a list that cannot be read leaves that out.
    if (templates.status === 'fulfilled') setTeams(templates.value.templates);
  }, [send]);

  useEffect(() => {
    if (isConnected) void load();
  }, [load, isConnected]);

  useEffect(() => {
    const reload = () => { void load(); };
    const offAgents = subscribe(MessageType.NATIVE_AGENTS_UPDATED, reload);
    const offTeams = subscribe(MessageType.NATIVE_TEAM_TEMPLATES_UPDATED, reload);
    return () => { offAgents(); offTeams(); };
  }, [subscribe, load]);

  /** Takes the list an answer carries. */
  const apply = useCallback((agents: NativeAgentList) => {
    generation.current += 1;
    setList(agents);
  }, []);

  const setEnabled = useCallback(async (name: string, enabled: boolean) => {
    setToggling(name);
    setError('');
    try {
      apply(await send<NativeAgentList>(MessageType.SET_NATIVE_AGENT_ENABLED, { name, enabled }));
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setToggling(null);
    }
  }, [send, apply]);

  return { list, teams, error, setError, toggling, isConnected, send, load, apply, setEnabled };
}

export type Agents = ReturnType<typeof useAgents>;
