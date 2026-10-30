import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';
import type { EngineEventEnvelope } from '@/shared';
import { i18n } from '@/i18n';

/** A UI projection, never a Claude transcript entry. Original envelopes remain attached. */
export function projectNativeEvent(messages: LoadedMessageDto[], envelope: EngineEventEnvelope): LoadedMessageDto[] {
  const event = envelope.event;
  const journalId = `native-journal:${envelope.sessionId}`;
  const journal = messages.find(message => message.uuid === journalId);
  const toolLabel = (name: string) => {
    if (!name.startsWith('mcp_')) return name;
    const snapshots = (journal?.nativeEvents ?? []).filter(frame => frame.event.type === 'toolset_snapshot');
    for (const frame of [...snapshots].reverse()) {
      if (frame.event.type !== 'toolset_snapshot') continue;
      const route = frame.event.mcp.find(tool => tool.modelName === name);
      if (route) return `${route.originalName} · ${route.serverId}`;
    }
    return name;
  };
  if (journal?.nativeEvents?.some(frame => frame.seq === envelope.seq)) return messages;
  let next = journal
    ? messages.map(message => message.uuid === journalId ? { ...message, nativeEvents: [...(message.nativeEvents ?? []), envelope] } : message)
    : [...messages, { type: LoadedMessageType.System, uuid: journalId, runtimeId: 'native' as const, nativeEvents: [envelope] }];
  const upsert = (id: string, type: LoadedMessageType, text: string, delta = false, streaming = false) => {
    const existing = next.find(message => message.uuid === id);
    const row: LoadedMessageDto = { ...existing, type, uuid: id, sessionId: envelope.sessionId,
      runtimeId: 'native', timestamp: existing?.timestamp ?? envelope.timestamp, isStreaming: streaming,
      ...(type === LoadedMessageType.User ? { deliveryState: undefined } : {}),
      message: { role: type === LoadedMessageType.User ? MessageRole.User : MessageRole.Assistant,
        content: delta ? `${typeof existing?.message?.content === 'string' ? existing.message.content : ''}${text}` : text } };
    next = existing ? next.map(message => message.uuid === id ? row : message) : [...next, row];
  };
  switch (event.type) {
    case 'turn_started': {
      next = next.filter(message => !(message.type === LoadedMessageType.Assistant && !message.runtimeId
        && message.isStreaming && Array.isArray(message.message?.content) && message.message.content.length === 0));
      const optimistic = next.find(message => message.uuid && message.uuid !== event.messageId
        && message.type === LoadedMessageType.User && !message.runtimeId && message.message?.content === event.content);
      if (optimistic) next = next.filter(message => message !== optimistic);
      const attachments = event.attachments?.map(attachment => attachment.fileName).join(', ');
      upsert(event.messageId, LoadedMessageType.User,
        attachments ? `${event.content}\n\n[${i18n.t('native.imageAttachments', { ns: 'chat' })}: ${attachments}]` : event.content);
      break;
    }
    case 'text_delta': upsert(event.messageId, LoadedMessageType.Assistant, event.text, true, true); break;
    case 'assistant_message': upsert(event.messageId, LoadedMessageType.Assistant, event.text); break;
    case 'tool_call':
      upsert(`native-tool:${event.toolCallId}`, LoadedMessageType.Assistant,
        `${toolLabel(event.name)}\n\n\`\`\`json\n${JSON.stringify(event.arguments, null, 2)}\n\`\`\``);
      break;
    case 'permission_requested': {
      const preview = event.preview && typeof event.preview === 'object' ? event.preview as Record<string, unknown> : {};
      if (preview.tool === 'mcp') upsert(`native-tool:${event.toolCallId}`, LoadedMessageType.Assistant,
        `${String(preview.serverName)} · ${String(preview.originalToolName)}\n\n\`\`\`json\n${JSON.stringify(event.arguments, null, 2)}\n\`\`\``);
      break;
    }
    case 'tool_result':
      upsert(`native-result:${event.toolCallId}`, LoadedMessageType.Assistant,
        `${event.mcp ? `${event.mcp.serverName} · ${event.mcp.originalToolName}` : toolLabel(event.name)}${event.outcome === 'unknown' ? ` — ${i18n.t('native.toolOutcomeUnknown', { ns: 'chat' })}` : event.outcome === 'terminated' ? ` — ${i18n.t('native.toolTerminated', { ns: 'chat' })}` : event.outcome === 'not_started' ? ` — ${i18n.t('native.toolNotStarted', { ns: 'chat' })}` : event.isError ? ` — ${i18n.t('native.toolError', { ns: 'chat' })}` : ''}\n\n\`\`\`\n${typeof event.content === 'string' ? event.content : JSON.stringify(event.content, null, 2)}\n\`\`\``);
      break;
    case 'error': upsert(`native-error:${envelope.seq}`, LoadedMessageType.Assistant, event.message); break;
    case 'provider_retry': {
      const text = event.reason === 'connection'
        ? i18n.t('native.retryConnection', { ns: 'chat', seconds: String(event.delaySeconds), attempt: String(event.attempt) })
        : i18n.t('native.retryNotice', { ns: 'chat', status: String(event.status), seconds: String(event.delaySeconds), attempt: String(event.attempt) });
      upsert(`native-retry:${event.requestId}:${event.attempt}`, LoadedMessageType.System, text);
      break;
    }
    case 'response_truncated':
      upsert(`native-truncated:${event.messageId}`, LoadedMessageType.System, i18n.t('native.responseTruncated', { ns: 'chat' }));
      break;
    case 'turn_budget_exhausted':
      upsert(`native-budget:${envelope.seq}`, LoadedMessageType.System, i18n.t('native.budgetExhausted', { ns: 'chat' }));
      break;
    case 'plan_updated': {
      const existing = next.find(message => message.uuid === 'native-plan');
      const row: LoadedMessageDto = {
        ...existing, type: LoadedMessageType.System, uuid: 'native-plan', sessionId: envelope.sessionId,
        runtimeId: 'native', timestamp: envelope.timestamp, nativePlan: event,
      };
      const journal = next.findIndex(message => message.uuid?.startsWith('native-journal:'));
      next = next.filter(message => message.uuid !== 'native-plan');
      if (journal >= 0) next.splice(journal + 1, 0, row);
      else next.push(row);
      break;
    }
    case 'prompt_context': {
      if (event.rules.length === 0 && event.skipped.length === 0) break;
      const loaded = event.rules.map(rule => rule.truncated ? `${rule.path} (${i18n.t('native.ruleTruncated', { ns: 'chat' })})` : rule.path);
      const skipped = event.skipped.map(rule => `${rule.path} (${rule.reason})`);
      const text = [
        loaded.length ? i18n.t('native.rulesLoaded', { ns: 'chat', files: loaded.join(', ') }) : '',
        skipped.length ? i18n.t('native.rulesSkipped', { ns: 'chat', files: skipped.join(', ') }) : '',
      ].filter(Boolean).join('\n');
      upsert('native-rules', LoadedMessageType.System, text);
      break;
    }
    case 'checkpoint_restore_finished':
      upsert(`native-restore:${event.restoreId}`, LoadedMessageType.System, event.message);
      break;
    case 'compaction_committed':
      if (!next.some(message => message.uuid === `native-compaction:${event.compactionId}`)) {
        next = [...next, { type: LoadedMessageType.System, uuid: `native-compaction:${event.compactionId}`,
          sessionId: envelope.sessionId, runtimeId: 'native', timestamp: envelope.timestamp, nativeCompaction: event }];
      }
      break;
    case 'turn_ended': next = next.map(message => message.runtimeId === 'native' ? { ...message, isStreaming: false } : message); break;
  }
  return next;
}

export function projectNativeHistory(events: EngineEventEnvelope[]): LoadedMessageDto[] {
  return events.reduce(projectNativeEvent, [] as LoadedMessageDto[]);
}
