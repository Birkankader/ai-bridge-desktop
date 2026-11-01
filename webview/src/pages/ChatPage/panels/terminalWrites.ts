/**
 * One ordered queue of keystrokes per terminal.
 *
 * xterm hands every keystroke to `onData` separately, and each write used to become
 * its own unsequenced IPC request. The host runs up to 16 handlers of one window at
 * once (spawned as separate tasks), so two quick keystrokes could reach the shell in
 * the wrong order. One send in flight per terminal, with whatever was typed meanwhile
 * coalesced into the next message, keeps the order the user typed and costs one round
 * trip per batch rather than one per key.
 */
export type TerminalWriteSender = (
  terminalId: string,
  data: string,
) => Promise<unknown>;

export interface TerminalWrites {
  /** Queue what was typed; it goes out in order, after anything already in flight. */
  push: (terminalId: string, data: string) => void;
  /** Drop what is still queued for a terminal that was closed. */
  forget: (terminalId: string) => void;
}

export function createTerminalWrites(send: TerminalWriteSender): TerminalWrites {
  const pending = new Map<string, string>();
  const inFlight = new Set<string>();

  async function flush(terminalId: string): Promise<void> {
    inFlight.add(terminalId);
    try {
      for (;;) {
        const data = pending.get(terminalId);
        if (data === undefined) break;
        pending.delete(terminalId);
        try {
          await send(terminalId, data);
        } catch {
          // A refused write must not wedge the keyboard: the next batch still goes.
        }
      }
    } finally {
      inFlight.delete(terminalId);
      // Typed between the last check and the removal above: start its own flush.
      if (pending.has(terminalId)) void flush(terminalId);
    }
  }

  return {
    push(terminalId, data) {
      if (!data) return;
      pending.set(terminalId, (pending.get(terminalId) ?? '') + data);
      if (!inFlight.has(terminalId)) void flush(terminalId);
    },
    forget(terminalId) {
      pending.delete(terminalId);
    },
  };
}
