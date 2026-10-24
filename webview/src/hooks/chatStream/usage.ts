import { LoadedMessageType } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';
import type { CliApiUsage } from '@/types/cli-events';
import type { ContextWindowUsage, ModelUsageEntry } from './types';

/**
 * Resolve modelUsage entry for the currently running model.
 * The CLI's modelUsage dict may be keyed by a form that differs slightly
 * from the `model` string in the same result event (e.g. `claude-opus-4-7`
 * vs `claude-opus-4-7[1m]`), so we try direct match, variant-suffix strip,
 * alias contains, and a single-key fallback before giving up.
 */
export function pickModelUsage(
  modelUsage: Record<string, ModelUsageEntry> | null | undefined,
  model: string | null | undefined,
): ModelUsageEntry | null {
  if (!modelUsage) return null;
  if (model && modelUsage[model]) return modelUsage[model];
  if (model) {
    const stripped = model.replace(/\[.*\]$/, '');
    if (stripped !== model && modelUsage[stripped]) return modelUsage[stripped];
    const lowered = model.toLowerCase();
    for (const alias of ['opus', 'sonnet', 'haiku']) {
      if (lowered.includes(alias) && modelUsage[alias]) return modelUsage[alias];
    }
    // Last chance: any key of modelUsage that shares a common stem with model
    for (const key of Object.keys(modelUsage)) {
      if (key && (model.startsWith(key) || key.startsWith(stripped))) return modelUsage[key];
    }
  }
  const keys = Object.keys(modelUsage);
  if (keys.length === 1) return modelUsage[keys[0]];
  return null;
}

/**
 * The context one main-agent request filled: its input plus both cache counts.
 * Not cumulative billing usage, and not the output the request generated.
 * Null when the usage carries no input count.
 */
export function contextTokensOf(usage: CliApiUsage | null | undefined): number | null {
  if (!usage || typeof usage.input_tokens !== 'number') return null;
  return usage.input_tokens
    + (usage.cache_creation_input_tokens ?? 0)
    + (usage.cache_read_input_tokens ?? 0);
}

/**
 * The usage to show for a transcript just loaded: that of the last assistant
 * entry whose usage has an input count, or null when there is none.
 */
export function restoredContextUsage(messages: LoadedMessageDto[]): ContextWindowUsage | null {
  for (let i = messages.length - 1; i >= 0; i--) {
    const msg = messages[i];
    if (msg.type === LoadedMessageType.Assistant && msg.message?.usage) {
      const totalTokens = contextTokensOf(msg.message.usage as CliApiUsage);
      if (totalTokens !== null) {
        return {
          totalTokens,
          // On session load modelUsage (result-only) is unavailable, so the real contextWindow
          // is unknown. With 0 the gauge shows the accurate value after the first result. Do not
          // put an arbitrary 200k here: on a 1M model that shows usage inflated 5x.
          contextWindow: 0,
          maxOutputTokens: 0,
        };
      }
    }
  }
  return null;
}
