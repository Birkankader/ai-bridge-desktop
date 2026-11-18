import { useChatStreamContext, useChatStreamMessages } from '@/contexts/ChatStreamContext';
import { useTranslation } from '@/i18n';
import type { EngineEventEnvelope } from '@/shared';
import { ConversationDialog } from './ConversationDialog';

function ComputerUseTiming({ events }: { events: EngineEventEnvelope[] }) {
  const { t } = useTranslation('chat');
  const runs = new Set<string>();
  const tools = new Map<string, { calls: number; succeeded: number; ms: number }>();
  let preparation = 0;
  for (const { runId, event } of events) {
    if (event.type !== 'tool_result' && event.type !== 'mcp_script_call') continue;
    if (typeof event.mcp?.roundTripMs !== 'number') continue;
    runs.add(runId);
    preparation += event.mcp.beforeDispatchMs ?? 0;
    const name = event.mcp.originalToolName;
    const totals = tools.get(name) ?? { calls: 0, succeeded: 0, ms: 0 };
    totals.calls++;
    if (!event.isError) totals.succeeded++;
    totals.ms += event.mcp.roundTripMs;
    tools.set(name, totals);
  }
  if (!runs.size) return null;
  let modelMs = 0, requests = 0, retries = 0;
  for (const { runId, event } of events) {
    if (!runs.has(runId)) continue;
    if (event.type === 'computer_use_timing') {
      requests++;
      modelMs += event.modelMs;
    }
    if (event.type === 'provider_retry' && event.purpose === 'chat') retries++;
  }
  return <section className="space-y-1 text-sm">
    <h3 className="font-medium">{t('native.computerTiming')}</h3>
    <p>{t('native.computerTimingModel', { modelMs, requests, retries })}</p>
    <p>{t('native.computerTimingPreparation', { ms: preparation })}</p>
    <ul>{[...tools].map(([name, { calls, succeeded, ms }]) =>
      <li key={name}>{t('native.computerTimingTool', { name, calls, succeeded, ms })}</li>)}</ul>
  </section>;
}

/**
 * Every original native/provider record of this conversation, complete, in a
 * dialog reached from the conversation tools (readability brief, "Developer
 * data in the transcript"). Nothing is deleted: the raw JSON moved out of the
 * reading flow, not away. While a chat runs its streaming records are kept
 * short (`appendLive`), and the dialog says so; reopening the chat reads them
 * all from the journal.
 */
export function NativeEventsDialog({ onClose }: { onClose: () => void }) {
  const messages = useChatStreamMessages();
  const { hasMoreOlder } = useChatStreamContext();
  const events = messages.flatMap(message => message.nativeEvents ?? []);
  const { t } = useTranslation('chat');
  return <ConversationDialog title={t('native.records')} onClose={onClose}>
    {!events.length ? <p className="p-4 text-sm text-text-secondary">{t('native.recordsEmpty')}</p> : (
      <div className="space-y-2 overflow-auto p-4">
        <p className="text-xs text-text-secondary">{t('native.recordsHint')}</p>
        {hasMoreOlder && <p className="text-xs text-text-secondary">{t('native.recordsNotLoaded')}</p>}
        {messages.some(message => message.nativeEventsShortened) && <p className="text-xs text-text-secondary">{t('native.recordsShortened')}</p>}
        {events.some(frame => frame.event.type === 'mcp_response') && <p className="text-xs text-text-secondary">{t('native.mcpOriginal')}</p>}
        <ComputerUseTiming events={events} />
        <pre className="max-h-[60vh] overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-hover p-2 font-mono text-xs">
          {JSON.stringify(events, null, 2)}
        </pre>
      </div>
    )}
  </ConversationDialog>;
}
