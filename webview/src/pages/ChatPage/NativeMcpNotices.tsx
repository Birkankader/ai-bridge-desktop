import { useMemo } from 'react';
import { useChatStreamMessages } from '@/contexts/ChatStreamContext';
import { useTranslation } from '@/i18n';
import type { EngineEventEnvelope } from '@/shared';

const NOTICES = new Set(['delegation_child_notice', 'delegation_recovered_results', 'delegation_effect_uncertain', 'delegation_uncertain', 'mcp_uncertain']);

/** Authoritative notices live outside summaries and survive original-journal reloads. */
export function NativeMcpNotices() {
  const messages = useChatStreamMessages();
  // Read again only when the chat changes, not at every render, and only the notices are kept.
  const events = useMemo(() => messages.flatMap(message =>
    message.nativeEvents?.filter(frame => NOTICES.has(frame.event.type)) ?? []), [messages]);
  return <NativeSafetyNotices events={events} />;
}

export function NativeSafetyNotices({ events }: { events: EngineEventEnvelope[] }) {
  const { t } = useTranslation('chat');
  return <>{events.flatMap(frame => frame.event.type === 'delegation_child_notice' ? [
    <section key={`${frame.sessionId}:${frame.seq}`} role="status" className="mx-4 my-2 space-y-1 rounded border border-border-default bg-surface-hover p-3 text-sm">
      <p className="font-medium">{t('delegation.childNotice')}</p>
      <p className="break-all text-xs">{frame.event.taskId} · {frame.event.childSessionId} · {frame.event.childRunId}</p>
      <p className="whitespace-pre-wrap break-words">{frame.event.message}</p>
    </section>,
  ] : frame.event.type === 'delegation_recovered_results' ? [
    <section key={`${frame.sessionId}:${frame.seq}`} role="status" className="mx-4 my-2 space-y-2 rounded border border-border-default bg-surface-hover p-3 text-sm">
      <p className="break-all font-medium">{t('delegation.recoveredResults', { id: frame.event.sourceRootRunId })}</p>
      <p className="text-xs text-text-secondary">{t('delegation.recoveredData')}</p>
      {frame.event.results.map(task => <details key={task.taskId}><summary>{task.title} · {t(`delegation.status.${task.status}`)}</summary>
        <p className="whitespace-pre-wrap break-words text-xs">{task.result?.text ?? task.error}</p>
      </details>)}
    </section>,
  ] : frame.event.type === 'delegation_effect_uncertain' ? [
    <section key={`${frame.sessionId}:${frame.seq}`} role="alert" className="my-2 space-y-1 rounded border border-state-warning-fg bg-surface-hover p-3 text-sm">
      <p className="font-medium">{t('delegation.status.uncertain')}</p><p className="break-all text-xs">{frame.event.toolCallId}</p>
      <p>{t('delegation.inspection')}</p><p className="whitespace-pre-wrap break-words">{frame.event.message}</p>
    </section>,
  ] : frame.event.type === 'delegation_uncertain' ? [
    <section key={`${frame.sessionId}:${frame.seq}`} role="alert" className="mx-4 my-2 space-y-1 rounded border border-state-warning-fg bg-surface-hover p-3 text-sm">
      <p className="font-medium">{t('delegation.status.uncertain')}</p>
      <p className="break-all text-xs">{frame.event.taskId} · {frame.event.childSessionId} · {frame.event.childRunId}</p>
      <p>{t('delegation.inspection')}</p><p className="whitespace-pre-wrap break-words">{frame.event.message}</p>
    </section>,
  ] : frame.event.type === 'mcp_uncertain' ? [
    <section key={`${frame.sessionId}:${frame.seq}`} role="alert" className="mx-4 my-2 space-y-1 rounded border border-border-default bg-surface-hover p-3 text-sm">
      <p className="font-medium">{t('native.mcpUnknown')}</p>
      <p className="break-all">{frame.event.serverName} · {frame.event.originalToolName} · {frame.event.toolCallId}</p>
      <p>{t('native.mcpInspect')}</p>
      <p className="break-all text-xs text-text-secondary">{frame.event.message}</p>
    </section>,
  ] : [])}</>;
}
