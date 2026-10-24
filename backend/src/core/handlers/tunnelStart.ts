import type { ConnectionManager } from '../../ws/connection-manager';
import type { Bridge } from '../../bridge/bridge-interface';
import type { IPCMessage } from '../types';
import { startTunnel, getTunnelStatus, TunnelError } from '../features/tunnel-manager';
import { serverPort } from '../../config/environment';
import { MessageType } from '../../shared';

export async function tunnelStartHandler(
  connectionId: string,
  message: IPCMessage,
  connections: ConnectionManager,
  _bridge: Bridge,
): Promise<void> {
  const port = typeof message.payload?.port === 'number' ? message.payload.port : serverPort;

  // ACK immediately so the frontend doesn't hit the 30s Bridge timeout
  await connections.sendTo(connectionId, MessageType.ACK, {
    requestId: message.requestId,
    status: 'ok',
  });

  // Run tunnel creation in background; deliver result via broadcast
  startTunnel(port)
    .then(async (tunnelUrl) => {
      // Guard: tunnel may have been stopped while waiting for readiness
      const status = getTunnelStatus();
      if (status.enabled && status.url) {
        await connections.broadcastToAll(MessageType.TUNNEL_STATUS, { enabled: true, url: tunnelUrl });
      }
    })
    .catch(async (err) => {
      // Guard: don't broadcast error if tunnel was intentionally stopped
      const status = getTunnelStatus();
      if (status.url !== null) return;
      const error = err instanceof Error ? err.message : String(err);
      const errorCode = err instanceof TunnelError ? err.code : 'unknown';
      await connections.broadcastToAll(MessageType.TUNNEL_STATUS, { enabled: false, url: null, error, errorCode });
    });
}
