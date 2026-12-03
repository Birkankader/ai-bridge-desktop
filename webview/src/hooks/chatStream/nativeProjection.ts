import { LoadedMessageType, MessageRole } from '@/dto/common';
import { ContentBlockType } from '@/dto/message/ContentBlockDto';
import type { Context, LoadedMessageDto, NativeImageRecord, NativeToolProjection } from '@/types';
import { ContextType } from '@/types';
import { toolArguments, type EngineEventEnvelope, type NativeTeamRecord } from '@/shared';
import { i18n } from '@/i18n';
import { appendLiveOutput } from './liveOutput';

type JournalProjection = {
  message: LoadedMessageDto;
  events: EngineEventEnvelope[];
  /** Only history replay dedupes by seq; streaming checks the envelope before copying. */
  seen?: Set<number>;
  /** A live record was joined to the one before it or lost its provider original. */
  shortened?: boolean;
};
/** Visible rows and one append-only originals list per session, updated in a single pass. */
type Projection = {
  messages: LoadedMessageDto[];
  positions: Map<string, number>;
  journals: Map<string, JournalProjection>;
  /** History replay tracks live rows itself, so turn ends need no full scan. */
  streamingIds?: Set<string>;
  /** Records arriving as the chat runs, which keep their streaming records short (`appendLive`). */
  live?: boolean;
};

const journalIdFor = (sessionId: string) => `native-journal:${sessionId}`;

/** The causes of a failed connection the core names (`provider::CONNECTION_CAUSES`). */
const CONNECTION_CAUSES = ['dns', 'refused', 'timeout', 'certificate', 'tls', 'closed', 'unreachable'];

/** The tool a reply was calling when it broke off, as the core's error names it (`provider::broke_in`). */
function brokenCall(message: string | undefined): string | undefined {
  const tool = message?.match(/ It broke off in a call to ([\w.-]+)\.$/)?.[1];
  return tool ? i18n.t('native.recoveryBrokenCall', { ns: 'chat', tool }) : undefined;
}

/** Why a connection to the provider failed, as a sentence, or nothing for a cause this window does not know. */
function connectionCause(cause: string | null | undefined): string | undefined {
  return cause && CONNECTION_CAUSES.includes(cause) ? i18n.t(`native.connectionCause.${cause}`, { ns: 'chat' }) : undefined;
}

/** A provider's frames: nothing in the window reads them back but the technical details. */
const isFrame = (event: EngineEventEnvelope['event']) => event.type === 'provider_frame' || event.type === 'provider_anomaly';

/** The pieces of one reply, one thought or one command's output, which read the same joined. */
function joins(before: EngineEventEnvelope['event'], next: EngineEventEnvelope['event']): boolean {
  if (before.type === 'text_delta' && next.type === 'text_delta') return before.messageId === next.messageId;
  if (before.type === 'reasoning_delta' && next.type === 'reasoning_delta') return before.messageId === next.messageId;
  return before.type === 'tool_output_delta' && next.type === 'tool_output_delta' && !next.skippedBytes
    && before.toolCallId === next.toolCallId && before.stream === next.stream;
}

function joined(before: EngineEventEnvelope, next: EngineEventEnvelope): EngineEventEnvelope {
  const { provider: _provider, ...kept } = next;
  const event = next.event;
  if (before.event.type === 'tool_output_delta' && event.type === 'tool_output_delta') {
    // A card shows the end of a command's output, so the joined record keeps no more than that.
    const text = appendLiveOutput(before.event.text, event.text, null);
    return { ...kept, event: { ...event, text, ...(before.event.skippedBytes ? { skippedBytes: before.event.skippedBytes } : {}) } };
  }
  const text = 'text' in before.event && 'text' in event ? `${before.event.text}${event.text}` : '';
  return { ...kept, event: { ...event, text } as EngineEventEnvelope['event'] };
}

/**
 * How a running chat keeps what it is sent. Every piece of a reply arrives twice, as the provider's
 * frame and as the text it carried, and a chat may stream for days, so keeping each one made the
 * window's memory grow with every token. As in the core's own copy, the newest frame stands for a run of
 * them, without the provider's original, and the pieces of one reply, thought or command output are
 * joined into one record with the newest seq; the rows read the same from it. The journal on disk keeps
 * every record as it was: reopening the chat shows each one. Returns whether anything was shortened.
 */
function appendLive(events: EngineEventEnvelope[], envelope: EngineEventEnvelope): boolean {
  const last = events[events.length - 1];
  const before = events[events.length - 2];
  if (isFrame(envelope.event)) {
    const { provider: _provider, ...kept } = envelope;
    if (last && isFrame(last.event)) {
      events[events.length - 1] = kept;
      return true;
    }
    if (last && before && isFrame(before.event) && last.event.type.endsWith('_delta')) {
      events.splice(events.length - 2, 1);
      events.push(kept);
      return true;
    }
    events.push(kept);
    return envelope.provider !== undefined;
  }
  if (last && joins(last.event, envelope.event)) {
    events[events.length - 1] = joined(last, envelope);
    return true;
  }
  if (last && before && isFrame(last.event) && joins(before.event, envelope.event)) {
    events[events.length - 2] = last;
    events[events.length - 1] = joined(before, envelope);
    return true;
  }
  events.push(envelope);
  return false;
}

function toolStatus(
  name: string,
  content: unknown,
  isError: boolean | undefined,
  outcome: 'completed' | 'error' | 'not_started' | 'unknown' | 'terminated' | undefined,
): NativeToolProjection['status'] {
  if (outcome === 'unknown' || outcome === 'terminated') return 'unknown';
  if (outcome === 'not_started') return 'not_started';
  if (isError) return 'error';
  // A command's exit status is its outcome: run_command reports a failed command as a
  // completed call with success:false, so isError alone would badge it as done.
  if (name === 'run_command' && content && typeof content === 'object'
    && typeof (content as { success?: unknown }).success === 'boolean') {
    return (content as { success: boolean }).success ? 'done' : 'error';
  }
  return 'done';
}

const WAIT_NOTICE = 'native-wait-notice';
/**
 * Rows that one id serves across runs, so a withdrawn turn never takes them away: the prompt-context
 * line, the provider wait line, the goal and plan rows, the journal, and the rows other operations made
 * (a restore, a summary) under their own ids.
 */
const SHARED_ROW_IDS = new Set(['native-rules', WAIT_NOTICE, 'native-goal', 'native-plan']);
const isSharedRow = (id: string | undefined) => !id || SHARED_ROW_IDS.has(id)
  || id.startsWith('native-journal:') || id.startsWith('native-restore:') || id.startsWith('native-compaction:');
/** The newest frame that matches (`findLast` is newer than the pages this app supports). */
function lastFrame(frames: EngineEventEnvelope[], match: (frame: EngineEventEnvelope) => boolean): EngineEventEnvelope | undefined {
  for (let index = frames.length - 1; index >= 0; index--) if (match(frames[index])) return frames[index];
  return undefined;
}
const thinkingId = (messageId: string) => `native-thinking:${messageId}`;

/**
 * A thinking row that stopped, with how long it thought: from its first piece to the record that
 * ended it, as a Claude block gets at its content_block_stop. Without it a finished block read
 * "Thinking" as if it were still going.
 */
function thinkingStopped(row: LoadedMessageDto, stoppedAt: string): LoadedMessageDto {
  const content = row.message?.content;
  const block = Array.isArray(content) ? content[0] : undefined;
  const duration = Date.parse(stoppedAt) - Date.parse(row.timestamp ?? '');
  if (!row.message || !block || block.type !== ContentBlockType.Thinking || 'durationMillis' in block || !Number.isFinite(duration)) {
    return { ...row, isStreaming: false };
  }
  return { ...row, isStreaming: false,
    message: { ...row.message, content: [{ ...block, durationMillis: Math.max(0, duration) }] } };
}

function rebuildPositions(projection: Projection) {
  projection.positions.clear();
  projection.messages.forEach((message, index) => {
    if (message.uuid) projection.positions.set(message.uuid, index);
  });
}

function applyNativeEvent(projection: Projection, envelope: EngineEventEnvelope, dedupe: boolean) {
  const { messages, positions } = projection;
  const event = envelope.event;
  const journalId = journalIdFor(envelope.sessionId);
  let journal = projection.journals.get(envelope.sessionId);
  if (journal?.seen?.has(envelope.seq)) return;
  if (!journal) {
    const nativeEvents: EngineEventEnvelope[] = [];
    const message: LoadedMessageDto = {
      type: LoadedMessageType.System, uuid: journalId, runtimeId: 'native', nativeEvents,
    };
    journal = { message, events: nativeEvents, ...(dedupe ? { seen: new Set<number>() } : {}) };
    projection.journals.set(envelope.sessionId, journal);
    messages.push(message);
    positions.set(journalId, messages.length - 1);
  }
  const active = journal;
  active.seen?.add(envelope.seq);
  if (!projection.live) active.events.push(envelope);
  else if (appendLive(active.events, envelope)) active.shortened = true;
  const journalIndex = positions.get(journalId)!;
  active.message = { ...messages[journalIndex], nativeEvents: active.events,
    ...(active.shortened ? { nativeEventsShortened: true } : {}) };
  messages[journalIndex] = active.message;
  const toolLabel = (name: string) => {
    if (!name.startsWith('mcp_')) return name;
    for (let index = active.events.length - 1; index >= 0; index--) {
      const frame = active.events[index];
      if (frame.event.type !== 'toolset_snapshot') continue;
      const route = frame.event.mcp.find(tool => tool.modelName === name);
      // A journal written before routes carried the server's name has only its id.
      if (route) return route.serverName ? `${route.serverName} · ${route.originalName}` : `${route.originalName} · ${route.serverId}`;
    }
    return name;
  };
  const upsert = (id: string, type: LoadedMessageType, text: string, delta = false, streaming = false, context?: Context[]) => {
    const existingIndex = positions.get(id);
    const existing = existingIndex === undefined ? undefined : messages[existingIndex];
    const row: LoadedMessageDto = { ...existing, type, uuid: id, sessionId: envelope.sessionId,
      runtimeId: 'native', nativeRunId: existing?.nativeRunId ?? envelope.runId,
      timestamp: existing?.timestamp ?? envelope.timestamp, isStreaming: streaming,
      ...(type === LoadedMessageType.User ? { deliveryState: undefined } : {}),
      ...(context ? { context } : {}),
      message: { role: type === LoadedMessageType.User ? MessageRole.User : MessageRole.Assistant,
        content: delta ? `${typeof existing?.message?.content === 'string' ? existing.message.content : ''}${text}` : text } };
    if (existingIndex === undefined) {
      messages.push(row);
      positions.set(id, messages.length - 1);
    } else {
      messages[existingIndex] = row;
    }
    if (streaming) projection.streamingIds?.add(id);
    else projection.streamingIds?.delete(id);
  };
  // A provider wait is one line at the end of the chat that goes away when the reply comes: over days
  // of a turn, a row per attempt would bury the work. The journal keeps every attempt.
  const clearWaitNotice = () => {
    const at = positions.get(WAIT_NOTICE);
    if (at === undefined) return;
    messages.splice(at, 1);
    rebuildPositions(projection);
  };
  const stopThinking = (messageId: string) => {
    const id = thinkingId(messageId);
    const at = positions.get(id);
    if (at === undefined || !messages[at].isStreaming) return;
    messages[at] = thinkingStopped(messages[at], envelope.timestamp);
    projection.streamingIds?.delete(id);
  };
  const upsertTool = (toolCallId: string, update: (tool: NativeToolProjection) => NativeToolProjection) => {
    const id = `native-tool:${toolCallId}`;
    const existingIndex = positions.get(id);
    const existing = existingIndex === undefined ? undefined : messages[existingIndex];
    const tool = update(existing?.nativeTool ?? { toolCallId, name: '', arguments: {}, status: 'running' });
    const row: LoadedMessageDto = { ...existing, type: LoadedMessageType.Assistant, uuid: id,
      sessionId: envelope.sessionId, runtimeId: 'native', nativeRunId: existing?.nativeRunId ?? envelope.runId,
      timestamp: existing?.timestamp ?? envelope.timestamp,
      message: { role: MessageRole.Assistant, content: tool.name }, nativeTool: tool };
    if (existingIndex === undefined) {
      messages.push(row);
      positions.set(id, messages.length - 1);
    } else {
      messages[existingIndex] = row;
    }
  };
  switch (event.type) {
    case 'turn_started': {
      if (!projection.streamingIds) {
        let removed = false;
        for (let index = messages.length - 1; index >= 0; index--) {
          const message = messages[index];
          if (message.type === LoadedMessageType.Assistant && !message.runtimeId
            && message.isStreaming && Array.isArray(message.message?.content) && message.message.content.length === 0) {
            messages.splice(index, 1);
            removed = true;
          }
        }
        const optimistic = messages.findIndex(message => message.uuid && message.uuid !== event.messageId
          && message.type === LoadedMessageType.User && !message.runtimeId && message.message?.content === event.content);
        if (optimistic >= 0) {
          messages.splice(optimistic, 1);
          removed = true;
        }
        if (removed) rebuildPositions(projection);
      }
      const team = event.attachments?.find((attachment): attachment is NativeTeamRecord => attachment.type === 'team');
      const stored = event.attachments?.filter((attachment): attachment is NativeImageRecord => attachment.type !== 'team') ?? [];
      const files = stored.filter(attachment => attachment.type === 'file');
      // Anything that is not a text file or a team is an image, as the provider projection reads it too.
      const images = stored.filter(attachment => attachment.type !== 'file');
      const attachments = files.map(attachment => attachment.fileName).join(', ');
      let content = attachments ? `${event.content}\n\n[${i18n.t('native.attachments', { ns: 'chat' })}: ${attachments}]` : event.content;
      if (team) content += `\n\n[${i18n.t('native.team.chip', { ns: 'chat', name: team.name })}]`;
      upsert(event.messageId, LoadedMessageType.User,
        content,
        false, false,
        files.length > 0
          ? files.map(attachment => ({
              type: ContextType.File,
              path: attachment.sourcePath ?? attachment.path,
              content: attachment.fileName,
            }))
          : undefined);
      if (images.length > 0) {
        const at = positions.get(event.messageId);
        if (at !== undefined) messages[at] = { ...messages[at], nativeImages: images } as LoadedMessageDto;
      }
      if (event.origin) {
        const at = positions.get(event.messageId);
        if (at !== undefined) messages[at] = { ...messages[at], nativeOrigin: event.origin } as LoadedMessageDto;
      }
      break;
    }
    case 'reasoning_delta': {
      clearWaitNotice();
      // Its own row, above the reply, drawn as a thinking block like any other agent's.
      const id = thinkingId(event.messageId);
      const at = positions.get(id);
      const before = at === undefined ? undefined : messages[at];
      const block = Array.isArray(before?.message?.content) ? before.message.content[0] : undefined;
      const thinking = `${block && 'thinking' in block ? block.thinking : ''}${event.text}`;
      const row: LoadedMessageDto = { ...before, type: LoadedMessageType.Assistant, uuid: id,
        sessionId: envelope.sessionId, runtimeId: 'native', nativeRunId: before?.nativeRunId ?? envelope.runId,
        timestamp: before?.timestamp ?? envelope.timestamp, isStreaming: true, message: { role: MessageRole.Assistant, content: [{ type: ContentBlockType.Thinking, thinking }] } };
      if (at === undefined) {
        messages.push(row);
        positions.set(id, messages.length - 1);
      } else {
        messages[at] = row;
      }
      projection.streamingIds?.add(id);
      break;
    }
    case 'text_delta':
      clearWaitNotice();
      stopThinking(event.messageId);
      upsert(event.messageId, LoadedMessageType.Assistant, event.text, true, true);
      break;
    case 'assistant_message':
      clearWaitNotice();
      stopThinking(event.messageId);
      upsert(event.messageId, LoadedMessageType.Assistant, event.text);
      break;
    case 'tool_call':
      upsertTool(event.toolCallId, tool => ({
        ...tool, name: toolLabel(event.name), arguments: toolArguments(event.arguments),
      }));
      break;
    case 'permission_requested': {
      const preview = event.preview && typeof event.preview === 'object' ? event.preview as Record<string, unknown> : undefined;
      upsertTool(event.toolCallId, tool => ({
        ...tool,
        name: tool.name || toolLabel(event.name),
        arguments: Object.keys(tool.arguments).length ? tool.arguments : toolArguments(event.arguments),
        ...(preview ? { preview } : {}),
      }));
      break;
    }
    case 'permission_resolved':
      if (!event.approved) {
        upsertTool(event.toolCallId, tool => ({ ...tool, status: 'declined' }));
      }
      break;
    case 'permission_granted':
      if (typeof event.rule === 'string' && event.rule !== '') {
        upsertTool(event.toolCallId, tool => ({ ...tool, allowedByRule: event.rule }));
      }
      break;
    case 'permission_rule_notice':
      upsert(`native-permission-rules:${envelope.seq}`, LoadedMessageType.System, event.message);
      break;
    case 'hook_run': {
      // A successful hook with nothing to say is quiet; it stays in the technical details only.
      const quiet = (event.decision === 'pass' || event.decision === 'allow')
        && !event.reason && !event.warning && !event.context && !event.systemMessage;
      if (quiet) break;
      const id = `native-hook:${envelope.seq}`;
      messages.push({
        type: LoadedMessageType.System, uuid: id, sessionId: envelope.sessionId,
        runtimeId: 'native', nativeRunId: envelope.runId, timestamp: envelope.timestamp, nativeHook: event,
      });
      positions.set(id, messages.length - 1);
      break;
    }
    case 'project_rules_notice': {
      const id = `native-rules:${envelope.seq}`;
      messages.push({
        type: LoadedMessageType.System, uuid: id, sessionId: envelope.sessionId,
        runtimeId: 'native', nativeRunId: envelope.runId, timestamp: envelope.timestamp, nativeRulesNotice: event.files,
      });
      positions.set(id, messages.length - 1);
      break;
    }
    case 'memory_saved': {
      if (!Array.isArray(event.entries) || event.entries.length === 0) break;
      const id = `native-memory-saved:${envelope.seq}`;
      messages.push({
        type: LoadedMessageType.System, uuid: id, sessionId: envelope.sessionId,
        runtimeId: 'native', nativeRunId: envelope.runId, timestamp: envelope.timestamp, nativeMemorySaved: event,
      });
      positions.set(id, messages.length - 1);
      break;
    }
    // What the app reminded the model of: one quiet line, so the user can see why it knew, and say
    // that a note did not help.
    case 'memory_recall': {
      const keys = (Array.isArray(event.entries) ? event.entries : []).map(entry => entry.key);
      if (keys.length === 0) break;
      const id = `native-memory-recall:${envelope.seq}`;
      upsert(id, LoadedMessageType.System,
        i18n.t('native.memoryNotice.recalled', { ns: 'chat', count: keys.length, keys: keys.join(', ') }));
      messages[positions.get(id)!] = { ...messages[positions.get(id)!], nativeMemoryRecall: event };
      break;
    }
    case 'hook_notice':
      upsert(`native-hook-notice:${envelope.seq}`, LoadedMessageType.System, event.message);
      break;
    // The app told the model it keeps getting the same answers: one quiet line, so the user sees why.
    case 'repeated_calls': {
      const names = Array.isArray(event.names) ? event.names : [];
      if (names.length === 0) break;
      upsert(`native-repeated-calls:${envelope.seq}`, LoadedMessageType.System,
        i18n.t('native.repeatedCalls', { ns: 'chat', count: names.length, names: names.join(' → '), times: event.times }));
      break;
    }
    case 'context_trimmed':
      upsert(`native-context-trimmed:${envelope.seq}`, LoadedMessageType.System, i18n.t('native.contextTrimmed', { ns: 'chat' }));
      break;
    case 'journal_repaired':
      upsert(`native-journal-repaired:${envelope.seq}`, LoadedMessageType.System,
        i18n.t('native.journalRepaired', { ns: 'chat', count: event.leftOut, file: event.keptAs }));
      break;
    case 'held_records_kept':
      upsert(`native-held-records-kept:${envelope.seq}`, LoadedMessageType.System,
        i18n.t('native.heldRecordsKept', { ns: 'chat', count: event.takenBack, file: event.keptAs }));
      break;
    case 'tool_intent': {
      const preview = event.preview && typeof event.preview === 'object' ? event.preview as Record<string, unknown> : undefined;
      upsertTool(event.toolCallId, tool => ({
        ...tool,
        name: tool.name || toolLabel(event.name),
        arguments: toolArguments(event.arguments),
        ...(preview ? { preview } : {}),
      }));
      break;
    }
    case 'tool_output_delta':
      upsertTool(event.toolCallId, tool => ({
        ...tool,
        liveOutput: appendLiveOutput(tool.liveOutput, event.text, event.skippedBytes
          ? i18n.t('native.liveOutputSkipped', { ns: 'chat', bytes: String(event.skippedBytes) })
          : null),
      }));
      break;
    case 'tool_result': {
      const status: NativeToolProjection['status'] = toolStatus(event.name, event.content, event.isError, event.outcome);
      upsertTool(event.toolCallId, tool => ({
        ...tool,
        name: event.mcp ? `${event.mcp.serverName} · ${event.mcp.originalToolName}` : (tool.name || toolLabel(event.name)),
        result: event.content,
        isError: event.isError,
        outcome: event.outcome,
        status: tool.status === 'declined' ? 'declined' : status,
      }));
      break;
    }
    case 'error': upsert(`native-error:${envelope.seq}`, LoadedMessageType.Assistant, event.message); break;
    case 'provider_retry': {
      const text = event.reason === 'connection'
        ? [i18n.t('native.retryConnection', { ns: 'chat', seconds: String(event.delaySeconds), attempt: String(event.attempt) }), connectionCause(event.cause)]
          .filter(Boolean).join(' ')
        : event.reason === 'shared'
          ? i18n.t('native.retryShared', { ns: 'chat', status: String(event.status ?? 429), seconds: String(event.delaySeconds) })
          : i18n.t('native.retryNotice', { ns: 'chat', status: String(event.status), seconds: String(event.delaySeconds), attempt: String(event.attempt) });
      clearWaitNotice();
      upsert(WAIT_NOTICE, LoadedMessageType.System, text);
      break;
    }
    case 'provider_recovery': {
      if (event.phase !== 'waiting') break;
      // The same request goes out again and answers from the start, so the partial text is gone.
      for (const id of event.messageId === null ? [] : [event.messageId, thinkingId(event.messageId)]) {
        if (!positions.has(id)) continue;
        messages.splice(positions.get(id)!, 1);
        projection.streamingIds?.delete(id);
        rebuildPositions(projection);
      }
      clearWaitNotice();
      // The provider's own words say why it is waiting, such as a used-up balance. An answer that was
      // not a model reply is named whole, and a connection that failed says what stopped it.
      const said = event.message?.match(/^Provider (?:returned HTTP \d+\.|reported an error:|is overloaded:) (.+)$/)?.[1]
        ?? event.message?.match(/^Provider answered with .+$/)?.[0]
        ?? brokenCall(event.message)
        ?? connectionCause(event.cause);
      upsert(WAIT_NOTICE, LoadedMessageType.System,
        [i18n.t('native.recoveryNotice', { ns: 'chat', seconds: String(event.delaySeconds), attempt: String(event.attempt) }), said]
          .filter(Boolean).join(' '));
      break;
    }
    case 'provider_sign_in_needed':
      clearWaitNotice();
      upsert(WAIT_NOTICE, LoadedMessageType.System, i18n.t('native.signInNeeded', { ns: 'chat' }));
      break;
    case 'provider_sign_in_finished':
      clearWaitNotice();
      break;
    case 'auto_continue':
    case 'steer_message':
      upsert(event.messageId, LoadedMessageType.User, event.content);
      break;
    case 'response_truncated':
      upsert(`native-truncated:${event.messageId}`, LoadedMessageType.System, i18n.t('native.responseTruncated', { ns: 'chat' }));
      break;
    case 'turn_budget_exhausted':
      upsert(`native-budget:${envelope.seq}`, LoadedMessageType.System, i18n.t('native.budgetExhausted', { ns: 'chat' }));
      break;
    case 'mcp_server_skipped':
      upsert(`native-mcp-skipped:${envelope.seq}`, LoadedMessageType.System,
        i18n.t('native.mcpServerSkipped', { ns: 'chat', server: event.serverName, message: event.message }));
      break;
    case 'model_switched':
      upsert(`native-model:${envelope.seq}`, LoadedMessageType.System,
        i18n.t('native.modelSwitched', { ns: 'chat', model: event.model, profile: event.profileName }));
      break;
    case 'native_apply':
      if (event.kind === 'file_revert') {
        const path = event.files
          .map((file) => file.displayPath ?? file.path)
          .join(', ');
        upsert(`native-revert:${event.applyId}`, LoadedMessageType.System,
          i18n.t('native.reverted', { ns: 'chat', path }));
      }
      break;
    case 'goal_set':
    case 'goal_updated': {
      const existingIndex = positions.get('native-goal');
      const existing = existingIndex === undefined ? undefined : messages[existingIndex];
      const before = existing?.nativeGoal;
      const goal = event.type === 'goal_set'
        ? { goalId: event.goalId, objective: event.objective, status: event.status, turnsUsed: event.turnsUsed, reason: null }
        : before?.goalId === event.goalId
          ? { ...before, status: event.status, turnsUsed: event.turnsUsed ?? before.turnsUsed, reason: event.reason ?? null }
          : undefined;
      if (!goal) break;
      const row: LoadedMessageDto = {
        ...existing, type: LoadedMessageType.System, uuid: 'native-goal', sessionId: envelope.sessionId,
        runtimeId: 'native', timestamp: envelope.timestamp, nativeGoal: goal,
      };
      if (existingIndex !== undefined) messages[existingIndex] = row;
      else {
        messages.push(row);
        rebuildPositions(projection);
      }
      break;
    }
    case 'plan_updated': {
      const existingIndex = positions.get('native-plan');
      const existing = existingIndex === undefined ? undefined : messages[existingIndex];
      const row: LoadedMessageDto = {
        ...existing, type: LoadedMessageType.System, uuid: 'native-plan', sessionId: envelope.sessionId,
        runtimeId: 'native', timestamp: envelope.timestamp, nativePlan: event,
      };
      if (existingIndex !== undefined) messages.splice(existingIndex, 1);
      const journalIndex = messages.findIndex(message => message.uuid?.startsWith('native-journal:'));
      if (journalIndex >= 0) messages.splice(journalIndex + 1, 0, row);
      else messages.push(row);
      rebuildPositions(projection);
      break;
    }
    case 'prompt_context': {
      const skills = event.skills ?? [];
      const skippedSkills = event.skippedSkills ?? [];
      if (event.rules.length === 0 && event.skipped.length === 0
        && skills.length === 0 && skippedSkills.length === 0) break;
      const loaded = event.rules.map(rule => rule.truncated ? `${rule.path} (${i18n.t('native.ruleTruncated', { ns: 'chat' })})` : rule.path);
      const skipped = event.skipped.map(rule => `${rule.path} (${rule.reason})`);
      const text = [
        loaded.length ? i18n.t('native.rulesLoaded', { ns: 'chat', files: loaded.join(', ') }) : '',
        skipped.length ? i18n.t('native.rulesSkipped', { ns: 'chat', files: skipped.join(', ') }) : '',
        // Only the catalogue reached the model, not the skills' text: a count, never a list of
        // every name that reads as if each one had been loaded. A skill read shows as its tool call.
        skills.length ? i18n.t('native.skillsListed', { ns: 'chat', number: skills.length }) : '',
        skippedSkills.length ? i18n.t('native.skillsSkipped', { ns: 'chat', files: skippedSkills.map(skill => skill.name).join(', ') }) : '',
      ].filter(Boolean).join('\n');
      upsert('native-rules', LoadedMessageType.System, text);
      break;
    }
    case 'turn_withdrawn': {
      // The turn's rows leave the transcript; one quiet line stays in their place. The journal, and
      // the technical details read from it, keep every record of the run.
      for (let index = messages.length - 1; index >= 0; index--) {
        const message = messages[index];
        if (message.nativeRunId !== event.withdrawnRunId || isSharedRow(message.uuid)) continue;
        if (message.uuid) projection.streamingIds?.delete(message.uuid);
        messages.splice(index, 1);
      }
      rebuildPositions(projection);
      // The plan row is shared, but the model no longer sees a plan this turn wrote: show the latest
      // plan of a turn that still counts, or none (the provider view does the same).
      const planAt = positions.get('native-plan');
      const lastPlan = lastFrame(active.events, frame => frame.event.type === 'plan_updated');
      if (planAt !== undefined && lastPlan?.runId === event.withdrawnRunId) {
        const withdrawnRuns = new Set(active.events
          .filter(frame => frame.event.type === 'turn_withdrawn')
          .map(frame => frame.event.type === 'turn_withdrawn' ? frame.event.withdrawnRunId : ''));
        const earlier = lastFrame(active.events, frame => frame.event.type === 'plan_updated' && !withdrawnRuns.has(frame.runId));
        if (earlier && earlier.event.type === 'plan_updated') {
          messages[planAt] = { ...messages[planAt], timestamp: earlier.timestamp, nativePlan: earlier.event };
        } else if (!active.shortened) {
          messages.splice(planAt, 1);
          rebuildPositions(projection);
        }
      }
      // A message stopped before any reply went back to the composer: it simply leaves, as in the CLI.
      if (event.reason !== 'stopped') {
        upsert(`native-withdrawn:${event.withdrawnRunId}`, LoadedMessageType.System, i18n.t('native.replyWithdrawn', { ns: 'chat' }));
      }
      break;
    }
    case 'checkpoint_restore_finished':
      upsert(`native-restore:${event.restoreId}`, LoadedMessageType.System, event.message);
      break;
    case 'compaction_committed':
      if (!positions.has(`native-compaction:${event.compactionId}`)) {
        messages.push({ type: LoadedMessageType.System, uuid: `native-compaction:${event.compactionId}`,
          sessionId: envelope.sessionId, runtimeId: 'native', timestamp: envelope.timestamp, nativeCompaction: event });
        positions.set(`native-compaction:${event.compactionId}`, messages.length - 1);
      }
      break;
    case 'turn_ended': {
      clearWaitNotice();
      // A thought that no reply followed, such as one that came after the reply, ends with the turn.
      const stopped = (message: LoadedMessageDto) => message.uuid?.startsWith('native-thinking:')
        ? thinkingStopped(message, envelope.timestamp)
        : { ...message, isStreaming: false };
      if (projection.streamingIds) {
        for (const id of projection.streamingIds) {
          const index = positions.get(id);
          if (index !== undefined && messages[index]?.isStreaming) {
            messages[index] = stopped(messages[index]);
          }
        }
        projection.streamingIds.clear();
      } else {
        messages.forEach((message, index) => {
          if (message.runtimeId === 'native' && message.isStreaming) {
            messages[index] = stopped(message);
          }
        });
      }
      messages.forEach((message, index) => {
        if (message.nativeTool?.status === 'running') {
          messages[index] = { ...message, nativeTool: { ...message.nativeTool, status: 'unknown' } };
        }
      });
      break;
    }
  }
}

/**
 * The row positions of a list a live projection made, for the next one to take instead of indexing the
 * whole chat again. Taken, never shared: React may run an updater twice with the same list.
 */
const livePositions = new WeakMap<LoadedMessageDto[], Map<string, number>>();

/** A UI projection, never a Claude transcript entry. Original envelopes remain attached. */
export function projectNativeEvent(messages: LoadedMessageDto[], envelope: EngineEventEnvelope): LoadedMessageDto[] {
  return projectNativeEvents(messages, [envelope]);
}

/** Several live records in one pass: one copy of the list and of each journal, however many arrived. */
export function projectNativeEvents(messages: LoadedMessageDto[], envelopes: EngineEventEnvelope[]): LoadedMessageDto[] {
  let positions = livePositions.get(messages);
  livePositions.delete(messages);
  if (!positions) {
    positions = new Map();
    for (let index = 0; index < messages.length; index++) {
      const uuid = messages[index].uuid;
      if (uuid) positions.set(uuid, index);
    }
  }
  const projection: Projection = { messages, positions, journals: new Map(), live: true };
  let copied = false;
  for (const envelope of envelopes) {
    let journal = projection.journals.get(envelope.sessionId);
    if (!journal) {
      const at = positions.get(journalIdFor(envelope.sessionId));
      const existing = at === undefined ? undefined : projection.messages[at];
      if (existing) {
        journal = { message: existing, events: [...(existing.nativeEvents ?? [])], shortened: existing.nativeEventsShortened };
        projection.journals.set(envelope.sessionId, journal);
      }
    }
    const events = journal?.events;
    const last = events?.[events.length - 1];
    // Records arrive in seq order, so only one at or below the newest can be a repeat.
    if (last && envelope.seq <= last.seq && events!.some(frame => frame.seq === envelope.seq)) continue;
    if (!copied) {
      projection.messages = messages.slice();
      copied = true;
    }
    applyNativeEvent(projection, envelope, false);
  }
  livePositions.set(projection.messages, projection.positions);
  return projection.messages;
}

export function projectNativeHistory(events: EngineEventEnvelope[]): LoadedMessageDto[] {
  const projection: Projection = { messages: [], positions: new Map(), journals: new Map(), streamingIds: new Set() };
  for (const envelope of events) applyNativeEvent(projection, envelope, true);
  return projection.messages;
}

/**
 * An older page of the journal in front of what the chat holds. Rows are not stitched together: every
 * record this window has, the running turn's included, is projected again in journal order, so a tool
 * whose name is in an older snapshot, the one goal row and the rest come out as one pass over the whole
 * journal would make them. Rows no record made (a send still on its way, its placeholder) stay at the end.
 */
export function prependNativeHistory(messages: LoadedMessageDto[], sessionId: string, older: EngineEventEnvelope[]): LoadedMessageDto[] {
  const journal = messages.find(message => message.uuid === journalIdFor(sessionId));
  const rows = projectNativeHistory([...older, ...(journal?.nativeEvents ?? [])].sort((a, b) => a.seq - b.seq));
  if (journal?.nativeEventsShortened) {
    const at = rows.findIndex(row => row.uuid === journal.uuid);
    if (at >= 0) rows[at] = { ...rows[at], nativeEventsShortened: true };
  }
  const made = new Set(rows.map(row => row.uuid));
  return [...rows, ...messages.filter(message => !message.uuid || !made.has(message.uuid))];
}
