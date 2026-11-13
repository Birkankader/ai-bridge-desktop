import { Component, ErrorInfo, ReactNode } from 'react';
import { reportClientError } from '@/api/errorReporting';
import { i18n } from '@/i18n';
import { ErrorNotice } from './ErrorNotice';

interface Props {
  children: ReactNode;
}

interface State {
  hasError: boolean;
  error: Error | null;
}

// Chromium (JCEF, Chrome), webpack-style, and the WebKit / Firefox wording of a failed dynamic import.
const CHUNK_LOAD_PATTERN =
  /Failed to fetch dynamically imported module|Loading chunk \d+ failed|ChunkLoadError|Importing a module script failed|error loading dynamically imported module/i;

export const CHUNK_RELOAD_GUARD_KEY = 'aibridge:chunk-reload-at';
export const CHUNK_RELOAD_COOLDOWN_MS = 5 * 60_000;

/**
 * True when an automatic reload may run now, and records it. A stale chunk after an upgrade is
 * fixed by one reload; a chunk that is still missing after it must not reload forever.
 * Without sessionStorage we cannot remember the attempt, so we never auto-reload.
 */
export function shouldAutoReloadAfterChunkError(storage: Pick<Storage, 'getItem' | 'setItem'> | undefined, now: number): boolean {
  try {
    if (!storage) return false;
    const last = Number(storage.getItem(CHUNK_RELOAD_GUARD_KEY) ?? 0);
    // `now >= last`: a stamp from the future (clock set back, VM resume) must not block reloads for good.
    if (Number.isFinite(last) && last > 0 && now >= last && now - last < CHUNK_RELOAD_COOLDOWN_MS) return false;
    storage.setItem(CHUNK_RELOAD_GUARD_KEY, String(now));
    return true;
  } catch {
    return false;
  }
}

export class ErrorBoundary extends Component<Props, State> {
  constructor(props: Props) {
    super(props);
    this.state = { hasError: false, error: null };
  }

  static getDerivedStateFromError(error: Error): State {
    return { hasError: true, error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error('[ErrorBoundary] Caught error:', error, info.componentStack);

    // Frontend error boundary → single client reporting path (the backend logs it).
    reportClientError(error, {
      source: 'render',
      componentStack: info.componentStack ?? undefined,
    });

    if (CHUNK_LOAD_PATTERN.test(error.message)) {
      // Reading window.sessionStorage itself can throw (blocked storage), so it is guarded here too.
      let storage: Storage | undefined;
      try {
        storage = window.sessionStorage;
      } catch {
        storage = undefined;
      }
      if (shouldAutoReloadAfterChunkError(storage, Date.now())) {
        console.warn('[ErrorBoundary] Chunk load failure - reloading once');
        window.location.reload();
      } else {
        console.warn('[ErrorBoundary] Chunk load failure again within the cooldown - showing the error instead of reloading');
      }
    }
  }

  render() {
    if (this.state.hasError) {
      return (
        <div className="h-screen w-full bg-surface-base font-ide-ui text-text-primary">
          <ErrorNotice
            variant="page"
            title={i18n.t('errorBoundary.somethingWentWrong', { ns: 'common' })}
            explanation={i18n.t('errorBoundary.windowExplanation', { ns: 'common' })}
            error={this.state.error}
            retryLabel={i18n.t('errorBoundary.reload', { ns: 'common' })}
            onRetry={() => window.location.reload()}
          />
        </div>
      );
    }

    return this.props.children;
  }
}
