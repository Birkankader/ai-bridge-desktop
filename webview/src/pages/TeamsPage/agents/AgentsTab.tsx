import { useState } from 'react';
import { useLocation, useNavigate } from 'react-router-dom';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import type { AgentsLocationState } from '@/hooks/useTeamsNavigation';
import { useTranslation } from '@/i18n';
import { Route, agentToPath, parseAgentNameFromPath, routeToPath, withWorkingDir } from '@/router/routes';
import {
  MessageType,
  parseFieldError,
  type NativeAgent,
  type NativeAgentDeleted,
  type NativeAgentDetail,
  type NativeAgentImported,
  type NativeAgentSaved,
} from '@/shared';
import { AgentEditor } from './AgentEditor';
import { AgentsList } from './AgentsList';
import { copyBase, copyContent, freeAgentName } from './agentRules';
import { NEW_AGENT_KEY } from './editorMemory';
import { deleteQuestion } from './questions';
import { useAgents } from './useAgents';

const messageOf = (caught: unknown) => parseFieldError(caught instanceof Error ? caught.message : String(caught)).message;

/**
 * The Subagents tab: every agent the core lists (the user's files, the plugins' and the app's) with
 * New agent and Import, and at `agents/<name>` one agent's editor; `agents` with `{newAgent: true}`
 * in the location's state is a new agent's editor (any word can be an agent's name, so a path
 * cannot say "new").
 */
export function AgentsTab() {
  const { t } = useTranslation('teams');
  const navigate = useNavigate();
  const location = useLocation();
  const name = parseAgentNameFromPath(location.pathname);
  const creating = name === null && (location.state as AgentsLocationState | null)?.newAgent === true;
  const agents = useAgents();
  const { confirm, confirmDialog } = useConfirmDialog();
  const [busy, setBusy] = useState(false);
  const { list, error, isConnected, send } = agents;
  const names = list?.agents.map(agent => agent.name) ?? [];

  const toList = () => navigate(withWorkingDir(routeToPath(Route.AGENTS)));
  const open = (agent: string, options?: { replace?: boolean }) => navigate(withWorkingDir(agentToPath(agent)), options);
  const create = () => navigate(withWorkingDir(routeToPath(Route.AGENTS)), { state: { newAgent: true } satisfies AgentsLocationState });

  /** One action of the list: one at a time, and what it refused is shown above the list. */
  const act = async (task: () => Promise<void>) => {
    setBusy(true);
    agents.setError('');
    try {
      await task();
    } catch (caught) {
      agents.setError(messageOf(caught));
    } finally {
      setBusy(false);
    }
  };

  const importFile = () => act(async () => {
    const answer = await send<NativeAgentImported>(MessageType.IMPORT_NATIVE_AGENT, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
    if (answer.status !== 'ok') return;
    agents.apply(answer.agents);
    open(answer.agent.name);
  });

  // A copy is saved at once under a free name and shows up on the list, as a team's copy does.
  const duplicate = (agent: NativeAgent) => act(async () => {
    const detail = await send<NativeAgentDetail>(MessageType.GET_NATIVE_AGENT, { name: agent.name });
    const content = copyContent(detail);
    if (!content) throw new Error(t('agents.copyUnavailable'));
    const answer = await send<NativeAgentSaved>(MessageType.CREATE_NATIVE_AGENT, { name: freeAgentName(names, copyBase(agent.name)), ...content });
    agents.apply(answer.agents);
  });

  // The question names the teams that use it, so the agent is read first.
  const remove = (agent: NativeAgent) => act(async () => {
    const detail = await send<NativeAgentDetail>(MessageType.GET_NATIVE_AGENT, { name: agent.name });
    if (!(await confirm(deleteQuestion(t, detail)))) return;
    const answer = await send<NativeAgentDeleted>(MessageType.DELETE_NATIVE_AGENT, {
      name: agent.name,
      ...(detail.sha256 ? { baseDigest: detail.sha256 } : {}),
    });
    agents.apply(answer.agents);
  });

  let body;
  if (!isConnected || !list) {
    body = error ? null : <p role="status" className="m-0 text-sm text-text-secondary">{t('agents.loading')}</p>;
  } else if (name !== null || creating) {
    // Keyed by its agent, so another agent (or a new one) is a fresh editor with its own draft.
    body = <AgentEditor key={name ?? NEW_AGENT_KEY} name={name} agents={agents} onBack={toList} onOpen={open} />;
  } else {
    body = (
      <AgentsList
        agents={list.agents}
        teams={agents.teams}
        budget={list.budget}
        toggling={agents.toggling}
        busy={busy}
        onCreate={create}
        onImport={() => { void importFile(); }}
        onToggle={(agent, enabled) => { void agents.setEnabled(agent.name, enabled); }}
        onEdit={(agent) => open(agent.name)}
        onDuplicate={(agent) => { void duplicate(agent); }}
        onDelete={(agent) => { void remove(agent); }}
      />
    );
  }

  return (
    <>
      {list?.notice && <p role="status" className="m-0 text-sm text-state-warning-fg">{list.notice}</p>}
      {error && <p role="status" data-agents-error className="m-0 text-sm text-state-error-fg">{error}</p>}
      {body}
      {confirmDialog}
    </>
  );
}
