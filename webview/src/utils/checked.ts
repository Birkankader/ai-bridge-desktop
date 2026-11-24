import { i18n } from '@/i18n';

/** Which text to show when a handler refuses without saying why. */
export type RefusalFallback =
  | 'requestFailed'
  | 'saveFailed'
  | 'loadSettingsFailed'
  | 'deleteConversationFailed'
  | 'renameConversationFailed'
  | 'answerFailed';

/**
 * Some handlers report a refusal in their ACK (`status: 'error'`) rather than failing the
 * request. Throw it, so it is never taken for a result, with the core's own words in `error`,
 * or the `common:refused.<fallback>` text in the user's language when the core gave none.
 */
export function checked<T>(response: T, fallback: RefusalFallback = 'requestFailed'): T {
  const value = response as T & { status?: string; error?: string };
  if (value?.status === 'error') throw new Error(value.error || i18n.t(`common:refused.${fallback}`));
  return response;
}
