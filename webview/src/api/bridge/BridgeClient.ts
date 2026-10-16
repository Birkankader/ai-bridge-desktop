/**
 * Compatibility wrapper.
 *
 * The existing API modules (SessionsApi, MessagesApi, ToolsApi) use it via
 * `import { BridgeClient } from '../bridge/BridgeClient'`.
 *
 * Re-exports Bridge as BridgeClient so they keep working without changing import paths.
 */
export { Bridge as BridgeClient, getBridge as getBridgeClient } from './Bridge';
