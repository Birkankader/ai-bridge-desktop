import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType, type NativeAgentList, type NativeTeamTemplate, type NativeTeamTemplateList } from '@/shared';

/** One of the user's teams as the review menu offers it: the template, and its agents that would read. */
export interface ReviewTeamChoice {
  template: NativeTeamTemplate;
  /** The agents of it that are on now, in its order (its list, then the agents its steps name). */
  agents: string[];
}

/**
 * The agents of a team that would review a pull request: its list, then the agents its plan's steps
 * name, each once, keeping only the ones that are on. The core decides again when the review starts.
 */
export function reviewingAgents(template: NativeTeamTemplate, usable: ReadonlySet<string>): string[] {
  const named: string[] = [];
  for (const agent of [...template.agents, ...(template.plan?.steps ?? []).map(step => step.agent ?? '')]) {
    if (agent && !named.includes(agent)) named.push(agent);
  }
  return named.filter(agent => usable.has(agent));
}

/**
 * The user's team templates for the review menu of a pull request, read when the page opens and again
 * when the teams or the agents change. A list that cannot be read offers no team; the default review
 * is always there.
 */
export function useReviewTeams(): ReviewTeamChoice[] {
  const { send, subscribe, isConnected } = useBridge();
  const [teams, setTeams] = useState<ReviewTeamChoice[]>([]);

  const load = useCallback(async () => {
    try {
      const [list, known] = await Promise.all([
        send<NativeTeamTemplateList>(MessageType.GET_NATIVE_TEAM_TEMPLATES, {}),
        send<NativeAgentList>(MessageType.GET_NATIVE_AGENTS, {}),
      ]);
      const usable = new Set((known?.agents ?? []).filter(agent => agent.enabled && !agent.problem).map(agent => agent.name));
      setTeams((list?.templates ?? []).map(template => ({ template, agents: reviewingAgents(template, usable) })));
    } catch {
      setTeams([]);
    }
  }, [send]);

  useEffect(() => {
    if (isConnected) void load();
  }, [isConnected, load]);

  useEffect(() => {
    const reload = () => { void load(); };
    const offTeams = subscribe(MessageType.NATIVE_TEAM_TEMPLATES_UPDATED, reload);
    const offAgents = subscribe(MessageType.NATIVE_AGENTS_UPDATED, reload);
    return () => { offTeams(); offAgents(); };
  }, [subscribe, load]);

  return teams;
}
