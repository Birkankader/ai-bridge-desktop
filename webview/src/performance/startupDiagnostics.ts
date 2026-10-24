/** Local, opt-in diagnostics. No prompts, paths, tokens or remote telemetry. */
export type StartupMilestone = 'module-ready' | 'websocket-connected' | 'composer-mounted'
  | 'composer-editable' | 'send-ready' | 'history-received' | 'history-committed';

export function createStartupRecorder(now: () => number, timeOrigin: number) {
  const milestones: Partial<Record<StartupMilestone, number>> = {};
  const longTasks: { startMs: number; durationMs: number }[] = [];
  let longTaskCount = 0;
  let longTaskTotalMs = 0;
  return {
    mark(name: StartupMilestone) {
      if (milestones[name] === undefined) milestones[name] = now();
    },
    has(name: StartupMilestone) { return milestones[name] !== undefined; },
    addLongTask(startMs: number, durationMs: number) {
      if (!Number.isFinite(startMs) || !Number.isFinite(durationMs) || durationMs < 0) return;
      longTaskCount++;
      longTaskTotalMs += durationMs;
      longTasks.push({ startMs, durationMs });
      if (longTasks.length > 128) longTasks.shift();
    },
    snapshot() {
      return { id: `page-${timeOrigin}`, timeOrigin, documentStartMs: 0,
        milestones: { ...milestones }, longTaskCount, longTaskTotalMs,
        longTasks: longTasks.map(task => ({ ...task })) };
    },
  };
}

type Recorder = ReturnType<typeof createStartupRecorder>;
declare global {
  interface Window { __aiBridgePerformance?: Pick<Recorder, 'snapshot'> }
}
let recorder: Recorder | undefined;

/** Enable only with ?diagnostics=performance. Ordinary sessions have no observer. */
export function installStartupDiagnostics(): () => void {
  if (new URLSearchParams(window.location.search).get('diagnostics') !== 'performance') return () => {};
  const current = createStartupRecorder(() => performance.now(), performance.timeOrigin);
  recorder = current;
  window.__aiBridgePerformance = { snapshot: current.snapshot };
  let observer: PerformanceObserver | undefined;
  try {
    observer = new PerformanceObserver(list => {
      for (const entry of list.getEntries()) current.addLongTask(entry.startTime, entry.duration);
    });
    observer.observe({ type: 'longtask', buffered: true });
  } catch { /* Older hosts still provide milestone timings. */ }
  const stop = () => {
    observer?.disconnect();
    window.removeEventListener('pagehide', onPageHide);
    if (recorder === current) recorder = undefined;
  };
  const onPageHide = (event: PageTransitionEvent) => {
    if (!event.persisted) stop();
  };
  window.addEventListener('pagehide', onPageHide);
  return stop;
}

export function markStartup(name: StartupMilestone): void { recorder?.mark(name); }
export function markHistoryCommitted(): void {
  if (recorder?.has('history-received')) recorder.mark('history-committed');
}
