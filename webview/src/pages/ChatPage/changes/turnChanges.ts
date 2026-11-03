import { LoadedMessageType } from '@/dto/common';
import { ContentBlockType, type ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import type { EngineEventEnvelope } from '@/shared';
import { isContentBlockArray, type LoadedMessageDto } from '@/types';
import { computeSessionChanges, type ComputeSessionChangesOptions, type SessionFileChange } from './sessionChanges';

/** One turn of the conversation, as the review's "By turn" view lists it. */
export interface TurnChange {
  key: string;
  /** Its place among the conversation's turns, counting those that changed nothing. */
  number: number;
  /** What started it: the user's words. */
  label: string;
  files: SessionFileChange[];
  /** The commands it ran. What they changed is not in `files`: only git can say. */
  commands: string[];
  /** The built-in agent's run, which is also the turn's checkpoint id. */
  runId?: string;
}

const COMMAND_TOOLS = new Set(['run_command', 'start_process', 'Bash', 'PowerShell']);

function textOfContent(content: unknown): string {
  if (typeof content === 'string') return content;
  if (!isContentBlockArray(content as never)) return '';
  return (content as Array<{ type?: string; text?: unknown }>)
    .map((block) => (block.type === ContentBlockType.Text && typeof block.text === 'string' ? block.text : ''))
    .join('');
}

/** Whether a user entry is something the user sent, not a tool's result coming back. */
function isSend(message: LoadedMessageDto): boolean {
  if (message.type !== LoadedMessageType.User) return false;
  const content = message.message?.content;
  if (typeof content === 'string') return true;
  return isContentBlockArray(content) && !content.some((block) => block.type === ContentBlockType.ToolResult);
}

function commandOf(input: Record<string, unknown> | undefined): string {
  const command = input?.command;
  return typeof command === 'string' ? command : '';
}

/** The commands an external agent's entries ran, in order. */
function commandsOfEntries(messages: readonly LoadedMessageDto[]): string[] {
  const commands: string[] = [];
  for (const message of messages) {
    if (message.type !== LoadedMessageType.Assistant) continue;
    const content = message.message?.content;
    if (!isContentBlockArray(content)) continue;
    for (const block of content) {
      if (block.type !== ContentBlockType.ToolUse) continue;
      const tool = block as ToolUseBlockDto;
      if (COMMAND_TOOLS.has(tool.name)) commands.push(commandOf(tool.input));
    }
  }
  return commands;
}

/** The built-in agent's turns in one journal row: every event of a run belongs to the turn it started. */
function nativeTurns(journal: LoadedMessageDto, options: ComputeSessionChangesOptions): Array<Omit<TurnChange, 'number'>> {
  const runs = new Map<string, EngineEventEnvelope[]>();
  for (const envelope of journal.nativeEvents ?? []) {
    const run = runs.get(envelope.runId);
    if (run) run.push(envelope);
    else runs.set(envelope.runId, [envelope]);
  }
  const turns: Array<Omit<TurnChange, 'number'>> = [];
  for (const [runId, events] of runs) {
    const started = events.find((envelope) => envelope.event.type === 'turn_started')?.event;
    if (started?.type !== 'turn_started') continue;
    const commands: string[] = [];
    for (const { event } of events) {
      if (event.type === 'tool_call' && COMMAND_TOOLS.has(event.name)) commands.push(commandOf(event.arguments));
    }
    turns.push({
      key: runId,
      runId,
      label: started.content,
      files: computeSessionChanges([{ ...journal, nativeEvents: events }], options),
      commands,
    });
  }
  return turns;
}

/**
 * What each turn of the loaded messages changed, in the order they ran. A turn of the built-in agent
 * is a run of its journal; a turn of an external agent runs from one send to the next. Each is worked
 * out by the same function as the whole conversation's changes, on that turn's part of the messages.
 *
 * Only what the loaded messages record is here: a child agent's edits are in its own journal, and
 * older pages not loaded are absent.
 */
export function computeTurnChanges(messages: readonly LoadedMessageDto[], options: ComputeSessionChangesOptions = {}): TurnChange[] {
  const turns: TurnChange[] = [];
  const add = (turn: Omit<TurnChange, 'number'>) => turns.push({ ...turn, number: turns.length + 1 });

  let entries: LoadedMessageDto[] = [];
  let send: LoadedMessageDto | null = null;
  const flush = () => {
    if (send) {
      add({
        key: send.uuid ?? `send-${turns.length}`,
        label: textOfContent(send.message?.content),
        files: computeSessionChanges(entries, options),
        commands: commandsOfEntries(entries),
      });
    }
    entries = [];
    send = null;
  };

  for (const message of messages) {
    if (message.nativeEvents?.length) {
      flush();
      nativeTurns(message, options).forEach(add);
    } else if (isSend(message)) {
      flush();
      send = message;
    } else {
      entries.push(message);
    }
  }
  flush();
  return turns;
}
