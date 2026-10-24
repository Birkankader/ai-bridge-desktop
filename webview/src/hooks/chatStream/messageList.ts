import { ContentBlockType } from '@/dto/message/ContentBlockDto';
import type { TextBlockDto } from '@/dto/message/ContentBlockDto';
import type { LoadedMessageDto } from '@/types';

/**
 * Id for an entry created here rather than read from the CLI. The `msg-` prefix
 * is what tells such an entry apart (SEND_RECORDED, rewindTargets rely on it).
 */
export function generateMessageId(): string {
  return `msg-${Date.now()}-${Math.random().toString(36).substr(2, 9)}`;
}

/**
 * Whether a CLI `user` entry will occupy a row of its own in the transcript.
 *
 * Most `user` entries the CLI streams mid-turn are plumbing: a `tool_result`
 * belongs to the tool call that requested it, and a skill-expanded prompt
 * belongs to the Skill invocation — `mergeToolResults` folds both into the
 * tool_use above and drops the standalone bubble. What is left is a plain text
 * entry the CLI authored on its own behalf, such as a Stop hook's feedback,
 * which does get its own bubble.
 *
 * Used to decide whether inserting the entry should close off the streaming
 * assistant message above it; splitting that bubble for an entry that renders
 * nothing would leave a visible seam for no reason.
 */
export function rendersAsOwnBubble(message: LoadedMessageDto): boolean {
  // Folded into its Skill tool_use by mergeToolResults.
  if (message.sourceToolUseID) return false;

  const content = message.message?.content;
  if (typeof content === 'string') return content.trim().length > 0;
  if (!Array.isArray(content)) return false;

  // A tool_result block is folded into the tool call that requested it.
  if (content.some(b => b.type === ContentBlockType.ToolResult)) return false;

  return content.some(
    b => (b.type === ContentBlockType.Text && (b as TextBlockDto).text?.trim())
      || b.type === ContentBlockType.Image,
  );
}

/**
 * The list with `message` added, inserted by timestamp order.
 * During streaming, CLI-internal messages (compact summaries, skill prompts, etc.)
 * may arrive after later messages. Timestamp-based insertion keeps correct order.
 *
 * `atEnd` opts out of that ordering for entries that belong wherever they
 * arrive: messages the user just composed here, and locally created assistant
 * placeholders. Their position is "after everything currently on screen",
 * which is a statement about arrival, not about the clock.
 */
export function insertMessage(prev: LoadedMessageDto[], message: LoadedMessageDto, atEnd: boolean): LoadedMessageDto[] {
  if (atEnd) return [...prev, message];
  const ts = message.timestamp ? new Date(message.timestamp).getTime() : Infinity;
  // Fast path: most messages arrive in order (timestamp >= last message)
  const lastTs = prev.length > 0 && prev[prev.length - 1].timestamp
    ? new Date(prev[prev.length - 1].timestamp!).getTime()
    : 0;
  if (ts >= lastTs) {
    return [...prev, message];
  }
  // Out-of-order: find insertion point via binary search
  let lo = 0, hi = prev.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    const midTs = prev[mid].timestamp ? new Date(prev[mid].timestamp!).getTime() : 0;
    if (midTs <= ts) lo = mid + 1;
    else hi = mid;
  }
  const next = [...prev];
  next.splice(lo, 0, message);
  return next;
}

/** The list with `updates` applied to the entry whose uuid is `id`. */
export function patchMessage(prev: LoadedMessageDto[], id: string, updates: Partial<LoadedMessageDto>): LoadedMessageDto[] {
  return prev.map(msg =>
    msg.uuid === id ? { ...msg, ...updates } : msg
  );
}

/** An older page in front of the list, minus the entries whose uuid is already shown. */
export function mergeOlderMessages(prev: LoadedMessageDto[], older: LoadedMessageDto[]): LoadedMessageDto[] {
  const existingUuids = new Set(prev.map(m => m.uuid).filter(Boolean));
  const filteredNew = older.filter(m => !m.uuid || !existingUuids.has(m.uuid));
  return [...filteredNew, ...prev];
}
