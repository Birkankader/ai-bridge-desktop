import { useState, useCallback, useEffect, useRef } from 'react';
import { useApi } from '@/contexts/ApiContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { getBridgeClient } from '@/api/bridge/BridgeClient';
import type { CliControlRequestEvent } from '@/types';
import { MessageType, isEngineEventEnvelope, toolArguments, type NativeTaskPlan } from '@/shared';
import { i18n } from '@/i18n';
import { useSessionParent } from './useSessionParent';

export interface PendingToolRequest {
  runId?: string;
  nativePreview?: unknown;
  sessionId: string;
  controlRequestId: string;
  toolName: string;
  toolUseId: string;
  input: Record<string, unknown>;
  status?: 'sending' | 'held';
  error?: string;
}

/** The command card's extra decisions: network for this run, and a prefix rule the user typed. */
export interface PermissionAnswerOptions {
  network?: boolean;
  rulePrefix?: string;
  ruleScope?: 'chat' | 'all';
  /** The value typed into a `request_secret` card. Sent with this one answer and kept nowhere. */
  secret?: string;
  /** What the user chose on an `ask_user` card, by question text. */
  answers?: Record<string, string>;
  /** The plan as the user left it on a `propose_task_plan` card. */
  plan?: NativeTaskPlan;
  /** Called with the core's acknowledgement once the answer is taken, such as the message an `offer_new_chat` card moves. */
  onAccepted?: (response: Record<string, unknown>) => void;
}

const keyOf = (sessionId: string, requestId: string) => JSON.stringify([sessionId, requestId]);

/** Backend snapshots restore unanswered questions after navigation/reconnect. */
export function usePendingToolRequests(acceptsTool: (name: string) => boolean) {
  const api = useApi();
  const { currentSessionId, workingDirectory } = useSessionContext();
  const childChat = useSessionParent(currentSessionId, workingDirectory);
  const sessionRef = useRef(currentSessionId);
  sessionRef.current = currentSessionId;
  const [requests, setRequests] = useState<PendingToolRequest[]>([]);
  const processed = useRef(new Set<string>());
  const sending = useRef(new Set<string>());

  useEffect(() => {
    const bridge = getBridgeClient();
    const parse = (event: CliControlRequestEvent, sessionId: string): PendingToolRequest | null => {
      const request = event.request;
      if (event.type !== 'control_request' || !event.request_id
        || request?.subtype !== 'can_use_tool' || !acceptsTool(request.tool_name ?? '')) return null;
      return { sessionId, controlRequestId: event.request_id, toolName: request.tool_name!,
        toolUseId: request.tool_use_id ?? '', input: request.input ?? {} };
    };
    const offEvent = bridge.subscribe(MessageType.CLI_EVENT, message => {
      const sessionId = message.sessionId ?? sessionRef.current;
      if (!sessionId) return;
      const event = message.payload as unknown as CliControlRequestEvent;
      if ((event?.type as string) === 'result' && !message.payload?.parent_tool_use_id && !message.payload?.parentToolUseID) {
        setRequests(prev => prev.filter(r => r.sessionId !== sessionId));
        return;
      }
      if ((event?.type as string) === 'control_cancel_request') {
        setRequests(prev => prev.filter(r => r.sessionId !== sessionId || r.controlRequestId !== event.request_id));
        return;
      }
      if (!event) return;
      const pending = parse(event, sessionId);
      if (!pending || processed.current.has(keyOf(sessionId, pending.controlRequestId))) return;
      setRequests(prev => prev.some(r => r.sessionId === sessionId && r.controlRequestId === pending.controlRequestId)
        ? prev : [...prev, pending]);
    });
    const offLoad = bridge.subscribe(MessageType.SESSION_LOADED, message => {
      const sessionId = message.payload?.sessionId as string | undefined;
      // An older page says nothing about what is waiting now: the active run is in the newest turn.
      if (message.payload?.prepend) return;
      if (sessionId && message.payload?.runtimeId === 'native' && Array.isArray(message.payload.engineEvents)) {
        const outstanding = new Map<string, PendingToolRequest>();
        if (message.payload.nativeRunActive === true) {
          for (const frame of message.payload.engineEvents) {
            if (!isEngineEventEnvelope(frame)) continue;
            const { event, runId } = frame;
            if (event.type === 'permission_requested' && acceptsTool(event.name)) {
              outstanding.set(event.requestId, { sessionId, runId, controlRequestId: event.requestId,
                toolUseId: event.toolCallId, toolName: event.name, input: toolArguments(event.arguments), nativePreview: event.preview });
            } else if (event.type === 'permission_resolved') outstanding.delete(event.requestId);
            else if (event.type === 'turn_ended') {
              for (const [id, request] of outstanding) { if (request.runId === runId) outstanding.delete(id); }
            }
          }
        }
        for (const request of outstanding.values()) processed.current.delete(keyOf(sessionId, request.controlRequestId));
        setRequests(previous => [...previous.filter(request => request.sessionId !== sessionId), ...outstanding.values()]);
        return;
      }
      const snapshot = message.payload?.pendingControlRequests as CliControlRequestEvent[] | undefined;
      if (!sessionId || !Array.isArray(snapshot)) return;
      const restored = snapshot.flatMap(event => {
        const request = parse(event, sessionId);
        if (!request) return [];
        processed.current.delete(keyOf(sessionId, request.controlRequestId));
        return [request];
      });
      setRequests(prev => [...prev.filter(r => r.sessionId !== sessionId), ...restored]);
    });
    const offNative = bridge.subscribe(MessageType.ENGINE_EVENT, message => {
      if (!isEngineEventEnvelope(message.payload)) return;
      const { sessionId, runId, event } = message.payload;
      if (event.type === 'permission_requested' && acceptsTool(event.name)) {
        if (processed.current.has(keyOf(sessionId, event.requestId))) return;
        setRequests(previous => previous.some(request => request.sessionId === sessionId && request.controlRequestId === event.requestId)
          ? previous : [...previous, { sessionId, runId, controlRequestId: event.requestId,
            toolUseId: event.toolCallId, toolName: event.name, input: toolArguments(event.arguments), nativePreview: event.preview }]);
      } else if (event.type === 'permission_resolved') {
        processed.current.add(keyOf(sessionId, event.requestId));
        setRequests(previous => previous.filter(request => request.sessionId !== sessionId || request.controlRequestId !== event.requestId));
      } else if (event.type === 'turn_ended') {
        setRequests(previous => previous.filter(request => request.sessionId !== sessionId || request.runId !== runId));
      }
    });
    const offResolved = bridge.subscribe(MessageType.PERMISSION_RESOLVED, message => {
      const sessionId = message.sessionId ?? sessionRef.current;
      const id = message.payload?.controlRequestId as string | undefined;
      if (!sessionId || !id) return;
      processed.current.add(keyOf(sessionId, id));
      setRequests(prev => prev.filter(r => r.sessionId !== sessionId || r.controlRequestId !== id));
    });
    const offEnd = bridge.subscribe(MessageType.STREAM_END, message => {
      const sessionId = message.sessionId ?? sessionRef.current;
      setRequests(prev => prev.filter(r => r.sessionId !== sessionId));
    });
    return () => { offEvent(); offLoad(); offNative(); offResolved(); offEnd(); };
  }, [acceptsTool]);

  const answer = useCallback(async (
    id: string,
    decision: 'approve' | 'session' | 'always' | 'deny',
    reason?: string,
    options?: PermissionAnswerOptions,
  ): Promise<boolean> => {
    const req = requests.find(r => r.sessionId === currentSessionId && r.controlRequestId === id);
    if (!req) return false;
    const key = keyOf(req.sessionId, id);
    if (sending.current.has(key) || processed.current.has(key)) return false;
    sending.current.add(key);
    const update = (patch: Partial<PendingToolRequest>) => setRequests(prev => prev.map(r =>
      r.sessionId === req.sessionId && r.controlRequestId === id ? { ...r, ...patch } : r));
    update({ status: 'sending', error: undefined });
    try {
      // A child chat's own request belongs to its parent's task, which the core answers by its scope.
      const response = req.runId && childChat?.childSessionId === req.sessionId
        ? await getBridgeClient().request<{ status?: string; error?: string }>(MessageType.ANSWER_NATIVE_TASK_PERMISSION, {
          workingDir: workingDirectory, rootSessionId: childChat.rootSessionId, rootRunId: childChat.rootRunId,
          taskId: childChat.taskId, childSessionId: childChat.childSessionId, childRunId: childChat.childRunId,
          requestId: id, toolCallId: req.toolUseId, approved: decision !== 'deny',
          ...(options?.network ? { network: true } : {}),
          ...(decision === 'session' ? { session: true } : {}),
          ...(decision === 'deny' && reason ? { reason } : {}),
        })
        : req.runId
        ? await getBridgeClient().request<{ status?: string; error?: string } & Record<string, unknown>>(MessageType.TOOL_RESPONSE, {
          sessionId: req.sessionId, runId: req.runId, controlRequestId: id, toolUseId: req.toolUseId,
          approved: decision !== 'deny',
          // "Allow in every chat" keeps the exact identity the card showed; the core refuses it otherwise.
          ...(decision === 'session' ? { scope: 'session' } : decision === 'always' ? { scope: 'always' } : {}),
          ...(options?.network ? { network: true } : {}),
          ...(decision !== 'deny' && options?.rulePrefix ? { rulePrefix: options.rulePrefix, ruleScope: options.ruleScope ?? 'chat' } : {}),
          ...(decision !== 'deny' && options?.secret ? { secretValue: options.secret } : {}),
          ...(decision !== 'deny' && options?.answers ? { answers: options.answers } : {}),
          ...(decision !== 'deny' && options?.plan ? { plan: options.plan } : {}),
          ...(reason ? { reason } : {}),
        })
        : decision === 'deny'
        ? await api.tools.deny(req.toolUseId, id, reason, req.sessionId)
        : decision === 'session'
          ? await api.tools.approveForSession(req.toolUseId, req.toolName, id, req.input, req.sessionId)
          : await api.tools.approve(req.toolUseId, id, req.input, req.sessionId);
      if (response?.status === 'error') {
        // Keep the core's own refusal (a rule, a stale request) so the card can say it in words.
        throw new Error(response.error || i18n.t('aibridge:errors.permissionResponse'));
      }
      if (response?.status === 'held') {
        update({ status: 'held' });
        return false;
      }
      processed.current.add(key);
      setRequests(prev => prev.filter(r => r.sessionId !== req.sessionId || r.controlRequestId !== id));
      if (response && typeof response === 'object') options?.onAccepted?.(response as Record<string, unknown>);
      return sessionRef.current === req.sessionId;
    } catch (caught) {
      update({ status: undefined, error: caught instanceof Error && caught.message
        ? caught.message
        : i18n.t('aibridge:errors.permissionResponse') });
      return false;
    } finally {
      sending.current.delete(key);
    }
  }, [api.tools, requests, currentSessionId, childChat, workingDirectory]);

  return {
    pending: requests.find(r => r.sessionId === currentSessionId) ?? null,
    approve: useCallback((id: string, options?: PermissionAnswerOptions) => answer(id, 'approve', undefined, options), [answer]),
    approveForSession: useCallback((id: string, options?: PermissionAnswerOptions) => answer(id, 'session', undefined, options), [answer]),
    approveForEveryChat: useCallback((id: string, options?: PermissionAnswerOptions) => answer(id, 'always', undefined, options), [answer]),
    approveWithRule: useCallback((id: string, prefix: string, scope: 'chat' | 'all') => answer(id, 'approve', undefined, { rulePrefix: prefix, ruleScope: scope }), [answer]),
    answerQuestion: useCallback((id: string, answers: Record<string, string>) => answer(id, 'approve', undefined, { answers }), [answer]),
    deny: useCallback((id: string, reason?: string) => answer(id, 'deny', reason), [answer]),
  };
}
