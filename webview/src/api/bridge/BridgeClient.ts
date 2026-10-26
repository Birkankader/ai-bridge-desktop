/**
 * Compatibility wrapper.
 *
 * The API modules (SessionsApi, ToolsApi, SoundsApi) use it via
 * `import { BridgeClient } from '../bridge/BridgeClient'`.
 *
 * Re-exports Bridge as BridgeClient so they keep working without changing import paths.
 */
export { Bridge as BridgeClient, getBridge as getBridgeClient } from './Bridge';
