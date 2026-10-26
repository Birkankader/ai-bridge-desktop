import { plainToInstance, ClassConstructor, ClassTransformOptions } from 'class-transformer';

const defaultTransformOptions: ClassTransformOptions = {
  excludeExtraneousValues: false,
  enableImplicitConversion: true,
};

/**
 * plainToInstance wrapper - applies the default options
 */
export function toInstance<T, V>(
  cls: ClassConstructor<T>,
  plain: V,
  options?: ClassTransformOptions
): T {
  return plainToInstance(cls, plain, { ...defaultTransformOptions, ...options });
}

/**
 * Message role
 */
export enum MessageRole {
  User = 'user',
  Assistant = 'assistant',
}

/**
 * Loaded message type (JSONL line type)
 */
export enum LoadedMessageType {
  User = 'user',
  Assistant = 'assistant',
  System = 'system',
  Result = 'result',
  Progress = 'progress',
  Summary = 'summary',
  Notification = 'notification',
  /**
   * Records the file backups a rewind can restore from. The CLI writes one per
   * user send, and its presence for a given uuid is how it answers "can the code
   * be rewound to this message" (issue #356).
   *
   * This entry is not drawn — `MessageBubble` returns null for it — so it exists
   * in the transcript purely as that answer.
   */
  FileHistorySnapshot = 'file-history-snapshot',
}
