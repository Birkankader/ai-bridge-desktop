export { ClaudeCodeApi, api, getApi } from './ClaudeCodeApi';
// New Bridge export
export { Bridge, getBridge, resetBridge } from './bridge/Bridge';
// Backward-compatible alias
export { BridgeClient, getBridgeClient } from './bridge/BridgeClient';
// Connector type
export type { Connector } from './bridge/Connector';
export { SessionsApi } from './modules/SessionsApi';
export { MessagesApi } from './modules/MessagesApi';
export { ToolsApi } from './modules/ToolsApi';
