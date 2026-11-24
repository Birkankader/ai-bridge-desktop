import { ContentBlockType } from '@/dto/message/ContentBlockDto';
import type { ImageBlockDto, ImageSourceDto, TextBlockDto } from '@/dto/message/ContentBlockDto';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import { ApiRecoveryStoppedError } from '@/hooks/apiRecoveryStoppedError';
import { ErrorCode, type ApiFailureKind } from '@/shared';
import { ContextType, getTextContent, type LoadedMessageDto } from '@/types';
import { generateMessageId } from '../messageList';
import { readApiRecoveryStatus, readTaskQueueSnapshot } from '../payloadGuards';
import { endStreaming, sealStreamingAssistant } from '../resets';
import type { ChatStreamRuntime } from '../runtime';
import type { AuthDiagnosis, ContextBreakdown, ContextPartId } from '../types';

/** API_RECOVERY_STATUS: the backend recovering from a failed API request. */
export function handleApiRecoveryStatus(rt: ChatStreamRuntime, message: IPCMessage): void {
  const payload = message.payload;
  // No payload, or the recovery finishing, both mean "nothing to show".
  if (!payload || payload.phase === 'idle') {
    rt.set.setApiRecoveryStatus(null);
    return;
  }
  const status = readApiRecoveryStatus(payload);
  if (!status) return;
  rt.set.setApiRecoveryStatus(status);
  if (status.phase === 'compacting' || status.phase === 'continuing') rt.set.setError(null);
}

/** CONTEXT_BUDGET: the backend's context-window figures. */
export function handleContextBudget(rt: ChatStreamRuntime, message: IPCMessage): void {
  const budget = message.payload;
  if (!budget || typeof budget.contextWindow !== 'number' || budget.contextWindow < 0 ||
    typeof budget.totalTokens !== 'number' || typeof budget.maxOutputTokens !== 'number') return;
  rt.set.setContextWindowUsage({
    totalTokens: budget.totalTokens,
    contextWindow: budget.contextWindow,
    maxOutputTokens: budget.maxOutputTokens,
    ...(typeof budget.cachedPromptTokens === 'number' ? { cachedPromptTokens: budget.cachedPromptTokens } : {}),
    ...readBreakdown(budget.breakdown),
    ...(typeof budget.turnsLeft === 'number' && budget.turnsLeft >= 0 ? { turnsLeft: budget.turnsLeft } : {}),
    ...(typeof budget.compactAt === 'number' && budget.compactAt > 0 ? { compactAt: budget.compactAt } : {}),
  });
}

const CONTEXT_PARTS: readonly ContextPartId[] = ['system', 'rules', 'tools', 'summary', 'dialogue', 'reasoning', 'toolOutput'];

/** The parts of the last request the core measured; parts this version does not know are left out. */
function readBreakdown(value: unknown): { breakdown?: ContextBreakdown } {
  if (!value || typeof value !== 'object' || !Array.isArray((value as { parts?: unknown }).parts)) return {};
  const raw = value as { parts: unknown[]; images?: unknown };
  const parts = raw.parts.flatMap(part => {
    const { id, tokens } = (part ?? {}) as { id?: unknown; tokens?: unknown };
    return CONTEXT_PARTS.includes(id as ContextPartId) && typeof tokens === 'number' && tokens >= 0
      ? [{ id: id as ContextPartId, tokens }]
      : [];
  });
  if (parts.length === 0) return {};
  return { breakdown: { parts, images: typeof raw.images === 'number' && raw.images > 0 ? raw.images : 0 } };
}

/** SERVICE_ERROR — process spawn/close errors (the backend's own event, not a CLI event) */
export function handleServiceError(rt: ChatStreamRuntime, message: IPCMessage): void {
  const payload = message.payload;
  const errorType = payload?.type as string | undefined;
  const reason = payload?.reason as string | undefined;
  const errorField = payload?.error as string | undefined;

  // Two payload shapes are supported:
  // Shape 1 (close handler): { type: 'CLI_EXIT_ERROR', reason: '...', error: '...' }
  // Shape 2 (spawn error):   { error: '...' }
  const errorMessage = reason || errorField || 'Unknown service error';
  const recoveryKind = payload?.errorCode === ErrorCode.API_RECOVERY_STOPPED ? payload.kind as ApiFailureKind | undefined : undefined;
  const err = recoveryKind
    ? new ApiRecoveryStoppedError(errorMessage, recoveryKind)
    : new Error(
      errorType
        ? `Service error: ${errorType} - ${errorMessage}`
        : `Service error: ${errorMessage}`
    );
  rt.set.setError(err);
  rt.latest.onErrorRef.current?.(err);
  endStreaming(rt);
}

/** AUTH_ERROR_DIAGNOSIS — env API key diagnostics on an auth error */
export function handleAuthErrorDiagnosis(rt: ChatStreamRuntime, message: IPCMessage): void {
  const payload = message.payload as AuthDiagnosis | undefined;
  if (payload?.envApiKeys?.length) {
    rt.set.setAuthDiagnosis(payload);
  }
}

/**
 * TASK_QUEUE_CHANGED. Local task metadata is separate from untouched CLI events.
 * A replaced or cancelled pending prompt was never executed, so remove its optimistic row.
 */
export function handleTaskQueueChanged(rt: ChatStreamRuntime, message: IPCMessage): void {
  const snapshot = readTaskQueueSnapshot(message.payload);
  if (!snapshot) return;
  const changed = snapshot.changedTask;
  const queuedIds = new Set(snapshot.tasks.filter(task => task.state === 'queued').map(task => task.userMessageId));
  rt.set.setMessages(prev => {
    const next = prev.filter(row => !(changed?.state === 'cancelled' && changed.userMessageId === row.uuid
      && (changed.startedAt === undefined || row.deliveryState === 'queued'))).map(row =>
      row.uuid && queuedIds.has(row.uuid) && row.deliveryState !== 'queued' ? { ...row, deliveryState: 'queued' as const } : row);
    // If startup fails before the admitted echo, show the attempted prompt
    // beside its service error instead of leaving it hidden as queued.
    const failed = changed?.state === 'failed' && changed.userMessageId
      ? next.find(row => row.uuid === changed.userMessageId && row.deliveryState === 'queued') : undefined;
    return failed ? [...next.filter(row => row !== failed), { ...failed, deliveryState: undefined }] : next;
  });
}

/**
 * USER_MESSAGE_BROADCAST. The backend echoes queued messages to peer views, and
 * admitted messages to every view. Stable IDs deduplicate the sender's optimistic copy.
 */
export function handleUserMessageBroadcast(rt: ChatStreamRuntime, message: IPCMessage): void {
  const content = (message.payload?.content as string) || '';
  const attachments = message.payload?.attachments as Array<{ type: string; fileName?: string; folderName?: string; mimeType?: string; base64?: string; absolutePath?: string }> | undefined;
  if (!content && !attachments?.length) return;
  const queued = message.payload?.deliveryState === 'queued';
  const uuid = (message.payload?.userMessageId as string) || generateMessageId();
  const images = attachments?.filter(attachment => attachment.type === 'image') ?? [];

  const userMessage: LoadedMessageDto = {
    type: LoadedMessageType.User,
    uuid,
    timestamp: new Date().toISOString(),
    message: { role: MessageRole.User, content: images.length ? [
      ...(content ? [{ type: ContentBlockType.Text, text: content } satisfies TextBlockDto] : []),
      ...images.map((image): ImageBlockDto => ({
        type: ContentBlockType.Image,
        source: { type: 'base64', media_type: image.mimeType, data: image.base64 } as ImageSourceDto,
      })),
    ] : content },
    // A team is not a file: the core's record of the turn names it in the message.
    context: attachments?.filter(attachment => attachment.type !== 'image' && attachment.type !== 'team').map(attachment => ({
      type: ContextType.File, path: attachment.absolutePath, content: attachment.fileName || attachment.folderName || '',
    })),
    ...(queued ? { deliveryState: 'queued' as const } : {}),
  };
  if (message.payload?.steering === true) sealStreamingAssistant(rt);
  if (!queued) rt.refs.optimisticTurnUserIdRef.current = uuid;
  // Capture the placeholder now: a later delta may create a different one
  // before React evaluates this update.
  const placeholderId = rt.refs.streamingMessageIdRef.current;
  rt.set.setMessages(prev => {
    const existing = prev.find(row => row.uuid === uuid);
    if (!existing) return [...prev, userMessage];
    if (queued) return prev.map(row => row.uuid === uuid
      ? message.payload?.queueUpdated === true
        ? { ...userMessage, timestamp: row.timestamp }
        : { ...row, deliveryState: 'queued' as const }
      : row);
    if (!existing.deliveryState) return prev;
    const delivered = { ...existing, deliveryState: undefined, timestamp: userMessage.timestamp };
    // A globally queued first send may have an empty optimistic placeholder.
    // Keep that placeholder after its send without touching an active reply.
    const placeholder = prev.find(row => row.uuid === placeholderId && Array.isArray(row.message?.content) && row.message.content.length === 0);
    return [...prev.filter(row => row.uuid !== uuid && row !== placeholder), delivered, ...(placeholder ? [placeholder] : [])];
  });
}

/**
 * STREAM_END — safety net for stream termination.
 * Cleans up streaming state even when neither result nor SERVICE_ERROR arrived.
 */
export function handleStreamEnd(rt: ChatStreamRuntime): void {
  if (rt.refs.streamingMessageIdRef.current) {
    console.warn('[useChatStream] STREAM_END received while still streaming — ending stream as safety net');
    endStreaming(rt);
  }
}

/*
 * SEND_RECORDED: the uuid the CLI recorded for the send whose turn just ended (#356).
 *
 * The CLI never echoes user messages back, so a send shown from this app's
 * own copy carries an id it minted here — and no CLI command accepts that
 * id. Attaching the real one lets the per-send actions work on the message
 * the user is looking at, instead of only after the session is reopened.
 *
 * Attached rather than substituted: replacing `uuid` would change the React
 * key and the section identity mid-session, which would reset things like a
 * collapsed reply under the user for no visible reason.
 */
export function handleSendRecorded(rt: ChatStreamRuntime, message: IPCMessage): void {
  const payload = message.payload as
    | { uuid?: string; canRewind?: boolean; text?: string }
    | undefined;
  if (!payload?.uuid) return;
  rt.set.setMessages(prev => {
    /*
     * Matched on the prompt text, not on position.
     *
     * "The last send" is not the send this turn belongs to: a `/model`
     * switch during the turn writes three more entries that read as sends,
     * and matching by position attached the uuid to one of those, leaving
     * the actual message without one — its menu then showed only "collapse".
     *
     * Only messages the webview is still holding under a locally minted id
     * are candidates: anything read from the transcript already carries the
     * CLI's own uuid and must not be relabelled.
     */
    const wanted = (payload.text ?? '').trim();
    if (!wanted) return prev;
    for (let i = prev.length - 1; i >= 0; i--) {
      const candidate = prev[i];
      if (candidate.type !== LoadedMessageType.User) continue;
      if (candidate.cliUuid) continue;
      if (candidate.deliveryState === 'queued') continue;
      if (!candidate.uuid?.startsWith('msg-')) continue;
      if (getTextContent(candidate).trim() !== wanted) continue;
      const updated = [...prev];
      updated[i] = { ...candidate, cliUuid: payload.uuid, canRewind: payload.canRewind };
      return updated;
    }
    return prev;
  });
}
