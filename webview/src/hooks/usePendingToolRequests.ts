import { useState, useCallback, useEffect, useRef } from 'react';
import { useApi } from '@/contexts/ApiContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { getBridgeClient } from '@/api/bridge/BridgeClient';
import type { CliControlRequestEvent } from '@/types';
import { MessageType } from '@/shared';
import { i18n } from '@/i18n';

export interface PendingToolRequest {
  sessionId: string;
  controlRequestId: string;
  toolName: string;
  toolUseId: string;
  input: Record<string, unknown>;
  status?: 'sending' | 'held';
  error?: string;
}

const keyOf = (sessionId: string, requestId: string) => JSON.stringify([sessionId, requestId]);

/** Backend snapshots restore unanswered questions after navigation/reconnect. */
export function usePendingToolRequests(acceptsTool: (name: string) => boolean) {
  const api = useApi();
  const { currentSessionId } = useSessionContext();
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
      const snapshot = message.payload?.pendingControlRequests as CliControlRequestEvent[] | undefined;
      if (!sessionId || message.payload?.prepend || !Array.isArray(snapshot)) return;
      const restored = snapshot.flatMap(event => {
        const request = parse(event, sessionId);
        if (!request) return [];
        processed.current.delete(keyOf(sessionId, request.controlRequestId));
        return [request];
      });
      setRequests(prev => [...prev.filter(r => r.sessionId !== sessionId), ...restored]);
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
    return () => { offEvent(); offLoad(); offResolved(); offEnd(); };
  }, [acceptsTool]);

  const answer = useCallback(async (id: string, decision: 'approve' | 'session' | 'deny', reason?: string): Promise<boolean> => {
    const req = requests.find(r => r.sessionId === currentSessionId && r.controlRequestId === id);
    if (!req) return false;
    const key = keyOf(req.sessionId, id);
    if (sending.current.has(key) || processed.current.has(key)) return false;
    sending.current.add(key);
    const update = (patch: Partial<PendingToolRequest>) => setRequests(prev => prev.map(r =>
      r.sessionId === req.sessionId && r.controlRequestId === id ? { ...r, ...patch } : r));
    update({ status: 'sending', error: undefined });
    try {
      const response = decision === 'deny'
        ? await api.tools.deny(req.toolUseId, id, reason, req.sessionId)
        : decision === 'session'
          ? await api.tools.approveForSession(req.toolUseId, req.toolName, id, req.input, req.sessionId)
          : await api.tools.approve(req.toolUseId, id, req.input, req.sessionId);
      if (response?.status === 'held') {
        update({ status: 'held' });
        return false;
      }
      processed.current.add(key);
      setRequests(prev => prev.filter(r => r.sessionId !== req.sessionId || r.controlRequestId !== id));
      return sessionRef.current === req.sessionId;
    } catch {
      update({ status: undefined, error: i18n.t('aibridge:errors.permissionResponse') });
      return false;
    } finally {
      sending.current.delete(key);
    }
  }, [api.tools, requests, currentSessionId]);

  return {
    pending: requests.find(r => r.sessionId === currentSessionId) ?? null,
    approve: useCallback((id: string) => answer(id, 'approve'), [answer]),
    approveForSession: useCallback((id: string) => answer(id, 'session'), [answer]),
    deny: useCallback((id: string, reason?: string) => answer(id, 'deny', reason), [answer]),
  };
}
