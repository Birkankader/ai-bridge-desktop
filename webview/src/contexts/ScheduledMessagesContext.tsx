import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  ReactNode,
} from 'react';
import { useBridgeContext } from './BridgeContext';
import { useSessionContext } from './SessionContext';
import toast from 'react-hot-toast';
import { MessageType, type ScheduledMessage } from '@/shared';
import { useTranslation } from '@/i18n';

interface ScheduledMessagesValue {
  /** The current session's reservations (all kinds), newest-relevant first. */
  reservations: ScheduledMessage[];
  /** Cancel a reservation by id. */
  cancel: (id: string) => void;
  /** Send a reservation now (a repeating one keeps its next run); the error is shown as a toast. */
  runNow: (id: string) => void;
  /** Pause or resume a repeating reservation. */
  setPaused: (id: string, paused: boolean) => void;
  // Panel UI state (mirrors WorkflowStateContext's Background tasks panel).
  panelOpen: boolean;
  openPanel: () => void;
  /** Open the panel of the chat the window is about to go to: it is on screen on arrival there. */
  openPanelIn: (sessionId: string) => void;
  closePanel: () => void;
  /** The reservation currently being edited (drives the edit popover), or null. */
  editing: ScheduledMessage | null;
  startEdit: (reservation: ScheduledMessage) => void;
  stopEdit: () => void;
}

const ScheduledMessagesContext = createContext<ScheduledMessagesValue | null>(null);

/**
 * Holds the current session's scheduled-message reservations plus the state for
 * the reservations panel (open/closed) and the edit flow. Sibling to
 * WorkflowStateContext: the backend already owns reservations (SCHEDULE /
 * CANCEL / UPDATE / GET_SCHEDULED_MESSAGES), so this context just requests the
 * list on session change and keeps it live via SCHEDULED_MESSAGE_UPDATED. Resets
 * on session change like the workflow panel.
 */
export function ScheduledMessagesProvider({ children }: { children: ReactNode }) {
  const { send, subscribe, isConnected } = useBridgeContext();
  const { currentSessionId } = useSessionContext();
  const { t } = useTranslation('chat');

  const [reservations, setReservations] = useState<ScheduledMessage[]>([]);
  const [panelOpen, setPanelOpen] = useState(false);
  const [editing, setEditing] = useState<ScheduledMessage | null>(null);

  // The chat that is to open with its panel. It holds for one arrival and is not carried as router
  // state, which would bring the panel back on every reload and every step back to that chat.
  const panelOnArrivalRef = useRef<string | null>(null);

  // Reset when the session changes (SSOT is the URL). The list is re-requested
  // by the effect below for the new session.
  useEffect(() => {
    setReservations([]);
    setPanelOpen(currentSessionId !== null && panelOnArrivalRef.current === currentSessionId);
    panelOnArrivalRef.current = null;
    setEditing(null);
  }, [currentSessionId]);

  // Request the current session's reservations, and keep them live via the
  // backend's SCHEDULED_MESSAGE_UPDATED broadcast (filtered to this session).
  useEffect(() => {
    if (!isConnected || !currentSessionId) return;

    let active = true;
    let receivedUpdate = false;
    void send<{ schedules?: ScheduledMessage[] }>(MessageType.GET_SCHEDULED_MESSAGES, { sessionId: currentSessionId })
      .then((res: { schedules?: ScheduledMessage[] }) => {
        if (!active || receivedUpdate) return;
        setReservations(Array.isArray(res?.schedules) ? res.schedules : []);
      })
      .catch(() => {
        /* best-effort; the UPDATED broadcast will refresh on the next change */
      });

    const unsub = subscribe(MessageType.SCHEDULED_MESSAGE_UPDATED, (message) => {
      const p = message.payload as
        | { sessionId?: string; schedules?: ScheduledMessage[] }
        | undefined;
      if (!active || !p || p.sessionId !== currentSessionId) return;
      receivedUpdate = true;
      setReservations(Array.isArray(p.schedules) ? p.schedules : []);
    });
    return () => {
      active = false;
      unsub();
    };
  }, [isConnected, currentSessionId, send, subscribe]);

  const openPanel = useCallback(() => setPanelOpen(true), []);
  const openPanelIn = useCallback((sessionId: string) => { panelOnArrivalRef.current = sessionId; }, []);
  const closePanel = useCallback(() => setPanelOpen(false), []);
  const startEdit = useCallback((reservation: ScheduledMessage) => setEditing(reservation), []);
  const stopEdit = useCallback(() => setEditing(null), []);

  const cancel = useCallback(
    (id: string) => {
      if (!currentSessionId) return;
      // The UPDATED broadcast refreshes the list; no optimistic mutation needed.
      void send(MessageType.CANCEL_SCHEDULED_MESSAGE, { sessionId: currentSessionId, id }).catch(
        () => {
          /* best-effort */
        },
      );
    },
    [currentSessionId, send],
  );

  const runNow = useCallback(
    (id: string) => {
      if (!currentSessionId) return;
      send(MessageType.RUN_SCHEDULED_MESSAGE, { sessionId: currentSessionId, id }).catch(
        (error: unknown) => {
          const text = error instanceof Error ? error.message : String(error);
          toast.error(t('scheduledMessages.runNowFailed', { error: text }));
        },
      );
    },
    [currentSessionId, send, t],
  );

  const setPaused = useCallback(
    (id: string, paused: boolean) => {
      if (!currentSessionId) return;
      // The UPDATED broadcast refreshes the list.
      void send(MessageType.UPDATE_SCHEDULED_MESSAGE, {
        sessionId: currentSessionId,
        id,
        paused,
      }).catch((error: unknown) => {
        const text = error instanceof Error ? error.message : String(error);
        toast.error(t('scheduledMessages.pauseFailed', { error: text }));
      });
    },
    [currentSessionId, send, t],
  );

  const value = useMemo<ScheduledMessagesValue>(
    () => ({
      reservations,
      cancel,
      runNow,
      setPaused,
      panelOpen,
      openPanel,
      openPanelIn,
      closePanel,
      editing,
      startEdit,
      stopEdit,
    }),
    [reservations, cancel, runNow, setPaused, panelOpen, openPanel, openPanelIn, closePanel, editing, startEdit, stopEdit],
  );

  return (
    <ScheduledMessagesContext.Provider value={value}>
      {children}
    </ScheduledMessagesContext.Provider>
  );
}

/** The reservations when a provider is mounted, null otherwise (a rail under test, a window with none). */
export function useScheduledMessagesOrNull(): ScheduledMessagesValue | null {
  return useContext(ScheduledMessagesContext);
}

export function useScheduledMessages(): ScheduledMessagesValue {
  const ctx = useContext(ScheduledMessagesContext);
  if (!ctx) throw new Error('useScheduledMessages must be used within a ScheduledMessagesProvider');
  return ctx;
}
