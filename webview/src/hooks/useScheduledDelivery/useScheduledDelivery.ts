import { useCallback, useEffect, useRef, useState } from 'react';
import { MessageType } from '@/shared';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';

type Delivery = { id: string; sessionId: string; message: string; occurrence?: string };
// A repeating reservation keeps its id, so each run is told apart by its occurrence: the
// second run must not be taken for a repeat push of the first.
const deliveryKey = ({ id, sessionId, occurrence }: Delivery) =>
  `${sessionId}:${id}:${occurrence ?? ''}`;

/**
 * Deliver through the normal composer path and acknowledge only confirmed task
 * admission. Failed sends leave the reservation available for a later attach
 * or edit. The delivery notification is one-way; it must not create a request
 * waiting for an ACK the backend never sends.
 *
 * Mount once in ChatPage. Session navigation finishes before sending, and only
 * one scheduled admission is pending per tab, even if delivery pushes repeat.
 */
export function useScheduledDelivery(): void {
  const { sendRaw, subscribe } = useBridgeContext();
  const { currentSessionId, inputMode, navigateToSession } = useSessionContext();
  const { sendMessage } = useChatStreamContext();
  const [, setDeliveryRevision] = useState(0);
  const pendingRef = useRef(new Map<string, Delivery>());
  const inFlightRef = useRef<string | null>(null);
  // Retain successful admissions until unmount so a repeated push can retry its
  // notification without submitting the same prompt again.
  const admittedRef = useRef(new Set<string>());
  const navigatingRef = useRef<string | null>(null);
  const mountedRef = useRef(false);
  const liveRef = useRef({ sendRaw, sendMessage, currentSessionId, inputMode, navigateToSession });
  liveRef.current = { sendRaw, sendMessage, currentSessionId, inputMode, navigateToSession };

  useEffect(() => {
    mountedRef.current = true;
    return () => { mountedRef.current = false; };
  }, []);

  const notifyDelivery = useCallback((delivery: Delivery, delivered: boolean) => {
    try {
      const sent = liveRef.current.sendRaw(MessageType.SCHEDULED_MESSAGE_DELIVERED, {
        id: delivery.id,
        sessionId: delivery.sessionId,
        ...(delivery.occurrence ? { occurrence: delivery.occurrence } : {}),
        ...(delivered ? {} : { delivered: false }),
      });
      if (!sent) {
        console.warn('[useScheduledDelivery] Not connected; delivery ACK for', delivery.id, 'not sent - the backend keeps the reservation and redelivers');
      }
    } catch (error) {
      // A lost notification leaves the backend reservation intact. Successful
      // admission remains remembered here, so redelivery only retries the ACK.
      console.error('[useScheduledDelivery] Failed to notify delivery:', error);
    }
  }, []);

  useEffect(() => subscribe(MessageType.DELIVER_SCHEDULED_MESSAGE, (msg) => {
    const p = msg.payload as Partial<Delivery> | undefined;
    if (!p?.id || !p.sessionId || typeof p.message !== 'string' || !p.message.trim()) return;
    const delivery: Delivery = {
      id: p.id,
      sessionId: p.sessionId,
      message: p.message,
      ...(typeof p.occurrence === 'string' && p.occurrence ? { occurrence: p.occurrence } : {}),
    };
    const key = deliveryKey(delivery);
    if (admittedRef.current.has(key)) {
      notifyDelivery(delivery, true);
      return;
    }
    // An older run of this reservation can never be pushed again, so its key is let go: the set
    // would otherwise hold one key per run for as long as the page lives.
    if (delivery.occurrence) {
      const prefix = `${delivery.sessionId}:${delivery.id}:`;
      for (const old of admittedRef.current) {
        if (old.startsWith(prefix)) admittedRef.current.delete(old);
      }
    }
    if (inFlightRef.current === key || pendingRef.current.has(key)) return;
    pendingRef.current.set(key, delivery);
    setDeliveryRevision((revision) => revision + 1);
  }), [subscribe, notifyDelivery]);

  useEffect(() => {
    if (inFlightRef.current) return;
    const next = pendingRef.current.entries().next().value;
    if (!next) return;
    const [key, delivery] = next;
    if (delivery.sessionId !== currentSessionId) {
      // The backend hint can be stale after a user navigation. Always verify
      // the actual target; never send a reservation into the currently open chat.
      if (navigatingRef.current !== key) {
        navigatingRef.current = key;
        liveRef.current.navigateToSession(delivery.sessionId);
      }
      return;
    }
    navigatingRef.current = null;
    pendingRef.current.delete(key);
    inFlightRef.current = key;
    void (async () => {
      let admitted = false;
      try {
        admitted = await liveRef.current.sendMessage(
          delivery.message, liveRef.current.inputMode, undefined, undefined,
          { scheduledMessageId: delivery.id },
        ) === true;
      } catch (error) {
        console.error('[useScheduledDelivery] Scheduled send failed:', error);
      }
      if (admitted) admittedRef.current.add(key);
      notifyDelivery(delivery, admitted);
      inFlightRef.current = null;
      if (mountedRef.current) setDeliveryRevision((revision) => revision + 1);
    })();
  });
}
