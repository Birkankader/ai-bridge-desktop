import type { EnterWhileRunning } from '@/types/settings';

/**
 * How a message sent while a reply runs is delivered once it is in the queue:
 * `steer` is the queue bar's Send now (the built-in agent ends its reply at its next step, Claude
 * Code takes the message into the running turn) and `interrupt` stops the reply and starts this
 * message, leaving the rest of the queue and the chat's background processes alone. No delivery
 * means the message simply waits its turn.
 */
export type SendDelivery = 'steer' | 'interrupt';

/**
 * Which delivery a send gets. Alt with the send key always stops the reply and sends; the plain
 * send key follows the `enterWhileRunning` setting. While no reply runs there is nothing to
 * deliver into, so the message is just sent.
 */
export function deliveryFor(
  press: { altKey: boolean; active: boolean },
  setting: EnterWhileRunning | undefined,
): SendDelivery | undefined {
  if (!press.active) return undefined;
  if (press.altKey) return 'interrupt';
  if (setting === 'steer' || setting === 'interrupt') return setting;
  return undefined;
}

/**
 * Alt+Enter: a send in either send-key mode (Enter or Ctrl/Cmd+Enter), because Alt is what asks to
 * stop the reply. Not while an IME is composing, on a touch device, or with another modifier.
 */
export function isAltEnterSend(event: {
  key: string;
  keyCode: number;
  altKey: boolean;
  shiftKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  isComposing: boolean;
  isMobile: boolean;
}): boolean {
  const isEnterKey = event.key === 'Enter' || event.keyCode === 13;
  return isEnterKey && event.altKey && !event.shiftKey && !event.ctrlKey && !event.metaKey
    && !event.isComposing && !event.isMobile;
}
