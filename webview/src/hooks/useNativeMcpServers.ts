import { useCallback, useEffect, useRef, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, NATIVE_MCP_AUTH_TIMEOUT_MS, NATIVE_MCP_DISCOVERY_TIMEOUT_MS, type NativeMcpServer, type NativeMcpServerConfig, type NativeMcpServersResult } from '@/shared';

function checked<T>(value: T): T {
  const response = value as T & { status?: string; error?: string };
  if (response?.status === 'error') throw new Error(response.error || 'Native MCP request failed');
  return value;
}

/** Native MCP owns its config and lifecycle; no Claude commands, probes, auth or registry hooks. */
export function useNativeMcpServers() {
  const { send, subscribe } = useBridgeContext();
  const [data, setData] = useState<NativeMcpServersResult>({ servers: [], configPath: '', supportedProtocolVersions: [] });
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState('');
  const [pending, setPending] = useState(false);
  const [discoveries, setDiscoveries] = useState<Record<string, string>>({});
  const [auths, setAuths] = useState<Record<string, true>>({});
  const active = useRef(new Map<string, string>());
  const alive = useRef(true);
  const generation = useRef(0);
  const mutating = useRef(false);
  const refresh = useCallback(async () => {
    const request = ++generation.current;
    try {
      const response = checked(await send<NativeMcpServersResult>(MessageType.GET_NATIVE_MCP_SERVERS));
      if (alive.current && request === generation.current) setData(response);
    } catch (e) { if (alive.current && request === generation.current) setError(e instanceof Error ? e.message : String(e)); }
    finally { if (alive.current && request === generation.current) setLoading(false); }
  }, [send]);
  useEffect(() => {
    alive.current = true; void refresh();
    const unsubscribe = subscribe(MessageType.NATIVE_MCP_SERVERS_UPDATED, () => { void refresh(); });
    return () => { alive.current = false; unsubscribe(); };
  }, [refresh, subscribe]);
  const mutate = async (type: MessageType, payload: Record<string, unknown>) => {
    if (mutating.current) return false;
    mutating.current = true; setPending(true); setError('');
    try {
      checked(await send(type, payload));
      await refresh(); return true;
    } catch (e) { if (alive.current) setError(e instanceof Error ? e.message : String(e)); return false; }
    finally { mutating.current = false; if (alive.current) setPending(false); }
  };
  const save = (name: string, config: NativeMcpServerConfig, server?: NativeMcpServer) => mutate(
    server ? MessageType.UPDATE_NATIVE_MCP_SERVER : MessageType.CREATE_NATIVE_MCP_SERVER,
    { name, config, ...(server ? { serverId: server.id, revision: server.revision } : {}) });
  const setEnabled = (server: NativeMcpServer, enabled: boolean) => mutate(MessageType.SET_NATIVE_MCP_SERVER_ENABLED,
    { serverId: server.id, revision: server.revision, enabled });
  const remove = (server: NativeMcpServer) => mutate(MessageType.DELETE_NATIVE_MCP_SERVER,
    { serverId: server.id, revision: server.revision });
  const discover = async (server: NativeMcpServer) => {
    if (active.current.has(server.id)) return;
    const discoveryId = crypto.randomUUID();
    active.current.set(server.id, discoveryId); setDiscoveries(Object.fromEntries(active.current)); setError('');
    try {
      checked(await send(MessageType.DISCOVER_NATIVE_MCP_SERVER, { serverId: server.id, revision: server.revision, discoveryId },
        { timeout: NATIVE_MCP_DISCOVERY_TIMEOUT_MS }));
    } catch (e) { if (alive.current && active.current.get(server.id) === discoveryId) setError(e instanceof Error ? e.message : String(e)); }
    finally {
      if (active.current.get(server.id) === discoveryId) active.current.delete(server.id);
      if (alive.current) { setDiscoveries(Object.fromEntries(active.current)); await refresh(); }
    }
  };
  const cancel = async (serverId: string, discoveryId: string) => {
    try { checked(await send(MessageType.CANCEL_NATIVE_MCP_DISCOVERY, { serverId, discoveryId })); }
    catch (e) { if (alive.current) setError(e instanceof Error ? e.message : String(e)); }
    // Keep the operation visible until discovery acknowledges transport cleanup.
  };
  const authenticate = async (server: NativeMcpServer) => {
    if (auths[server.id]) return;
    setAuths(current => ({ ...current, [server.id]: true })); setError('');
    try {
      checked(await send(MessageType.AUTHENTICATE_NATIVE_MCP_SERVER, { serverId: server.id, revision: server.revision },
        { timeout: NATIVE_MCP_AUTH_TIMEOUT_MS }));
    } catch (e) { if (alive.current) setError(e instanceof Error ? e.message : String(e)); }
    finally {
      if (alive.current) {
        setAuths(current => { const next = { ...current }; delete next[server.id]; return next; });
        await refresh();
      }
    }
  };
  const cancelAuth = async (server: NativeMcpServer) => {
    try { checked(await send(MessageType.CANCEL_NATIVE_MCP_AUTHENTICATION, { serverId: server.id })); }
    catch (e) { if (alive.current) setError(e instanceof Error ? e.message : String(e)); }
  };
  return { ...data, loading, error, pending, discoveries, auths, refresh, save, setEnabled, remove, discover, cancel, authenticate, cancelAuth };
}
