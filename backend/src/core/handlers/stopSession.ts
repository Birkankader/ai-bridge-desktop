import type { ConnectionManager } from '../../ws/connection-manager';
import type { Bridge } from '../../bridge/bridge-interface';
import type { IPCMessage } from '../types';
import { cancelApiRecovery, sendInterruptToProcess } from '../claude-process';
import { Claude } from '../claude';
import { MessageType } from '../../shared';
import { runtimeTasks } from '../features/runtime-tasks';

/**
 * Interrupt the current turn, leaving background tasks alone.
 *
 * Escape stops the foreground turn only, matching the CLI: there, Escape ends
 * the turn while background tasks keep running, and cancelling one is a
 * separate action (issue #330). We used to settle every running workflow of the
 * session here, so a single Escape also wiped the Background tasks panel.
 *
 * Nothing is left hanging on "running" by not settling here: when the CLI
 * process actually dies its `close` handler calls `workflowTracker.stopSession`,
 * which settles and drops the entries. That is the case this cleanup was for —
 * a live process still reports its own `task_notification`.
 */
export async function stopSessionHandler(
  connectionId: string,
  message: IPCMessage,
  connections: ConnectionManager,
  _bridge: Bridge,
): Promise<void> {
  // The chat names its session. A Stop pressed right after a chat's first send
  // can arrive before that send has subscribed this connection, which may
  // still be subscribed to the chat open before it.
  const named = message.payload?.sessionId;
  const sessionId = typeof named === 'string' && named ? named : connections.getClient(connectionId)?.subscribedSessionId;
  if (sessionId) {
    runtimeTasks(connections).limiter.cancelSession(sessionId);
    cancelApiRecovery(connections, sessionId);
    const session = connections.getSession(sessionId);
    if (session?.process) {
      console.error('[node-backend]', `Interrupting session ${sessionId} via stdin control_request`);
      // Send an interrupt over stdin instead of SIGTERM to stop gracefully.
      // The CLI stops the current turn but keeps processing messages queued in the stdin buffer.
      const sent = sendInterruptToProcess(connections, sessionId);
      if (!sent) {
        // If stdin is already closed, fall back to SIGTERM
        console.error('[node-backend]', `Interrupt failed, falling back to SIGTERM for ${sessionId}`);
        Claude.killTree(session.process);
      }
    }
  }
  await connections.sendTo(connectionId, MessageType.ACK, { requestId: message.requestId });
}
