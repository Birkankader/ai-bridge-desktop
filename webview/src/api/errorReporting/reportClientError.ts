import { getBridge } from '../bridge/Bridge';
import { MessageType } from '@/shared';

/**
 * Where in the frontend the error was caught. Sent verbatim to the backend so the
 * single backend reporting point can record which boundary fired (no renaming).
 */
export type ClientErrorSource = 'render' | 'window.onerror' | 'unhandledrejection';

interface ClientErrorContext {
  source: ClientErrorSource;
  componentStack?: string;
}

/**
 * The frontend's (webview's) single error reporting path (the frontend boundary of the 3-layer error boundary model).
 *
 * The webview never sends telemetry directly. Instead it sends a CLIENT_ERROR IPC message to the backend,
 * and the backend's single reporting point (reportBackendError) is responsible for sending it. All three
 * boundaries (ErrorBoundary / StreamSafeErrorBoundary / global window hooks) call only this function.
 *
 * fire-and-forget: send failures (not connected, etc.) are swallowed — error reporting must never affect app behavior.
 */
export function reportClientError(error: unknown, context: ClientErrorContext): void {
  try {
    const err = error instanceof Error ? error : new Error(String(error));
    const message: IPCMessage = {
      type: MessageType.CLIENT_ERROR,
      payload: {
        message: err.message,
        stack: err.stack ?? '',
        componentStack: context.componentStack ?? '',
        source: context.source,
      },
      timestamp: Date.now(),
    };
    // sendRaw returns false (drops the message) while disconnected; the try/catch also
    // guards getBridge(). Either way the next error, or the backend's own boundaries,
    // still cover us.
    getBridge().sendRaw(message);
  } catch {
    // Reporting must never affect the app — drop silently.
  }
}

/** Prevents registering the global hooks twice (so bootstrap registers them only once). */
let globalHooksInstalled = false;

/**
 * Registers, once, the global hooks that funnel runtime errors (window 'error') and unhandled promise
 * rejections (window 'unhandledrejection') into reportClientError. Called from the app bootstrap (main).
 */
export function installGlobalErrorHooks(): void {
  if (globalHooksInstalled) return;
  globalHooksInstalled = true;

  window.addEventListener('error', (event: ErrorEvent) => {
    // event.error may be missing (e.g. cross-origin scripts) — fall back to message then.
    reportClientError(event.error ?? new Error(event.message), { source: 'window.onerror' });
  });

  window.addEventListener('unhandledrejection', (event: PromiseRejectionEvent) => {
    reportClientError(event.reason, { source: 'unhandledrejection' });
  });
}
