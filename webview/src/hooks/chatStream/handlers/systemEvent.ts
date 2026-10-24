import type { CliSystemEvent } from '@/types/cli-events';
import { scheduleFlush } from '../deltas';
import type { ChatStreamRuntime } from '../runtime';

/** ── system ── (`api_retry` is handled before this, for every event kind.) */
export function handleSystemEvent(rt: ChatStreamRuntime, cliEvent: CliSystemEvent): void {
  if (cliEvent.subtype === 'init') {
    rt.set.setSystemInit(cliEvent);
    // system/init arrives only once per CLI spawn and carries the exact model key (e.g. `claude-opus-4-8[1m]`).
    // It is reused as the modelUsage lookup key for result.
    if (typeof cliEvent.model === 'string') rt.refs.currentModelRef.current = cliEvent.model;
  }
  // Live thinking-token estimate: the CLI emits cumulative counts on a
  // dedicated `system/thinking_tokens` event (no block index — always the
  // currently active thinking block). Stash it for the next RAF flush so
  // it lands on the same frame as the thinking text deltas.
  if (cliEvent.subtype === 'thinking_tokens') {
    const estimate = cliEvent.estimated_tokens;
    if (typeof estimate === 'number') {
      rt.refs.pendingThinkingTokensRef.current = estimate;
      scheduleFlush(rt);
    }
  }
  rt.latest.onSystemMessageRef.current?.(cliEvent);
}
