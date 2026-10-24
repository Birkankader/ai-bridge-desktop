/**
 * Public entry point of the chat stream hook. The implementation lives in
 * ./chatStream/ (see the module map in ./chatStream/useChatStream.ts); this
 * file only re-exports it, so the import path and the API stay as they were.
 */
export { useChatStream } from './chatStream/useChatStream';
export type { ApiRecoveryStatus, ApiRetryStatus, UseChatStreamOptions, UseChatStreamReturn } from './chatStream/types';

/** Re-export for backwards compatibility */
export type { LoadedMessageDto as LoadedMessage } from '@/types';
