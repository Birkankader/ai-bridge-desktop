import { useCallback, useState } from 'react';
import { StopIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { NativeProcessOutput } from './message-renderers/components/NativeProcessOutput';
import { useNativeProcesses, type NativeProcess } from './useNativeProcesses';

/**
 * The compact line above the composer that says the agent left something running,
 * with what it is printing on request and the one action that matters: stop it. The
 * list is the core's, pushed when a process starts or ends and loaded once when a
 * chat opens.
 */
export function NativeProcessesBar() {
  const { t } = useTranslation('chat');
  const { sessionId, running, stop: stopProcess } = useNativeProcesses();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [showOutput, setShowOutput] = useState(false);

  const stop = useCallback(
    async (process: NativeProcess) => {
      setBusy(true);
      setError(null);
      try {
        await stopProcess(process);
      } catch (caught) {
        setError(caught instanceof Error ? caught.message : t('processes.stopFailed'));
      } finally {
        setBusy(false);
      }
    },
    [stopProcess, t],
  );

  if (running.length === 0) return null;

  return (
    <div className="mx-auto w-full max-w-column px-4 pb-1 text-caption text-text-secondary">
      <div className="flex items-center gap-2">
        <span className="flex min-w-0 items-center gap-1.5">
          <span aria-hidden className="h-2 w-2 shrink-0 rounded-full bg-state-warning-fg" />
          <span role="status" aria-live="polite" className="shrink-0">
            {t('processes.running', { count: running.length })}
          </span>
          {running.length === 1 && (
            <span className="min-w-0 truncate font-mono text-text-tertiary" dir="ltr" title={running[0].command}>
              {running[0].command}
            </span>
          )}
        </span>
        <button
          type="button"
          aria-expanded={showOutput}
          onClick={() => setShowOutput((shown) => !shown)}
          className="flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
        >
          {showOutput ? t('processes.hideOutput') : t('processes.showOutput')}
        </button>
        {running.length === 1 ? (
          <button
            type="button"
            disabled={busy}
            onClick={() => void stop(running[0])}
            className="flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus disabled:opacity-50"
          >
            <StopIcon className="h-3.5 w-3.5" aria-hidden />
            {t('processes.stop')}
          </button>
        ) : (
          <button
            type="button"
            disabled={busy}
            onClick={() => void Promise.all(running.map((process) => stop(process)))}
            className="flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus disabled:opacity-50"
          >
            <StopIcon className="h-3.5 w-3.5" aria-hidden />
            {t('processes.stopAll')}
          </button>
        )}
        {error && <span className="text-state-error-fg">{error}</span>}
      </div>
      {showOutput && (
        <div className="mt-1 space-y-2">
          {running.map((process) => (
            <div key={process.processId}>
              {running.length > 1 && (
                <p className="m-0 mb-0.5 truncate font-mono text-text-tertiary" dir="ltr" title={process.command}>
                  {process.command}
                </p>
              )}
              <NativeProcessOutput sessionId={sessionId ?? undefined} processId={process.processId} />
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
