/** Public configuration only. Environment references are never expanded on the wire. */
export type NativeMcpBinding = { source: 'literal'; value: string }
  | { source: 'environment'; environmentVariable: string };

export type NativeMcpServerConfig = {
  type: 'stdio'; command: string; args: string[]; cwd: string;
  env: Record<string, NativeMcpBinding>;
} | {
  type: 'http' | 'sse'; url: string;
  headers: Record<string, { environmentVariable: string; prefix?: string }>;
};

export interface NativeMcpConfig {
  version: 1;
  servers: Array<{ id: string; name: string; revision: string; enabledRevision: string | null; config: NativeMcpServerConfig }>;
}

export interface NativeMcpServer {
  id: string;
  name: string;
  revision: string;
  enabled: boolean;
  config: NativeMcpServerConfig;
  status: 'disabled' | 'idle' | 'discovering' | 'ready' | 'failed' | 'needs-auth';
  error?: string;
  negotiatedProtocolVersion?: string;
  serverInfo?: unknown;
  /** Raw tool objects, without app-owned fields mixed into them. */
  tools?: Record<string, unknown>[];
  exposedTools?: Array<{ modelName: string; originalName: string; inputSchemaSha256: string; unavailableReason?: string }>;
  catalogueRevision?: string;
  resources?: Record<string, unknown>[];
  resourcesError?: string;
  resourceCatalogueRevision?: string;
  prompts?: Record<string, unknown>[];
  promptsError?: string;
  discoveryId?: string;
  originalDiscovery?: { initialize: unknown; list: unknown[]; resourcesList?: unknown[]; promptsList?: unknown[] };
}

export interface NativeMcpPromptArgument {
  name: string;
  description?: string;
  required?: boolean;
}

export interface NativeMcpPrompt {
  serverId: string;
  serverName: string;
  configRevision: string;
  name: string;
  title?: string;
  description?: string;
  arguments?: NativeMcpPromptArgument[];
}

export interface NativeMcpPromptsResult {
  prompts: NativeMcpPrompt[];
  errors: Array<{ serverId: string; serverName: string; error: string }>;
}

export interface NativeMcpPromptResult {
  serverId: string;
  serverName: string;
  name: string;
  title?: unknown;
  description?: unknown;
  messages: Array<{ role: 'user' | 'assistant'; text: string }>;
  excludedContent: Record<string, number>;
  totalBytes: number;
}

export interface NativeMcpServersResult {
  servers: NativeMcpServer[];
  configPath: string;
  supportedProtocolVersions: string[];
  /** The Code Mode setting in the global file, the only place it is read from. */
  codeMode?: boolean;
}

export interface NativeMcpPermissionPreview {
  tool: 'mcp'; proposalId: string; sessionId: string; runId: string; toolCallId: string;
  serverId: string; serverName: string; configRevision: string; transport: 'stdio' | 'http' | 'sse';
  endpointOrCommand: string; cwd?: string; originalToolName: string; modelToolName: string;
  arguments: Record<string, unknown>; inputSchema: Record<string, unknown>; inputSchemaSha256: string;
  catalogueRevision: string; protocolVersion: string; sideEffects: 'unknown'; checkpointCoverage: false;
}

export interface NativeMcpToolIdentity {
  /** Timings of a dispatched computer-use call, including approval in the preparation time. */
  beforeDispatchMs?: number; roundTripMs?: number;
  serverId: string; serverName: string; originalToolName: string; configRevision: string; catalogueRevision?: string;
}

export interface NativeMcpToolRoute {
  modelName: string; serverId: string; serverName?: string; configRevision: string; catalogueRevision: string;
  originalName: string; inputSchemaSha256: string;
}

/** 60 s discovery plus bounded transport cleanup; cancellation has its own short request. */
export const NATIVE_MCP_DISCOVERY_TIMEOUT_MS = 120_000;
/** The browser sign-in may take several minutes; the core's own listener expires after five. */
export const NATIVE_MCP_AUTH_TIMEOUT_MS = 340_000;
