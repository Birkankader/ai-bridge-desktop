import { Component, ErrorInfo, ReactNode } from 'react';
import { reportClientError } from '@/api/errorReporting';

interface SuppressedError {
  message: string;
  stack?: string;
  componentStack?: string;
  renderKey: string | number;
  timestamp: number;
}

declare global {
  interface Window {
    __suppressedRenderErrors?: SuppressedError[];
  }
}

interface Props {
  children: ReactNode;
  renderKey: string | number;
  fallback?: ReactNode;
}

interface State {
  hasError: boolean;
  errorRenderKey: string | number | null;
  /** Flag set right after getDerivedStateFromError — prevents a reset in getDerivedStateFromProps before errorRenderKey is fixed */
  pendingError: boolean;
}

export class StreamSafeErrorBoundary extends Component<Props, State> {
  constructor(props: Props) {
    super(props);
    this.state = { hasError: false, errorRenderKey: null, pendingError: false };
  }

  static getDerivedStateFromError(): Partial<State> {
    return { hasError: true, pendingError: true };
  }

  static getDerivedStateFromProps(props: Props, state: State): Partial<State> | null {
    // Right after an error: fix errorRenderKey to the current renderKey (prevents a reset)
    if (state.pendingError) {
      return { pendingError: false, errorRenderKey: props.renderKey };
    }
    // Reset the error state when renderKey changes (retry with new data)
    if (state.hasError && props.renderKey !== state.errorRenderKey) {
      return { hasError: false, errorRenderKey: null };
    }
    return null;
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    const entry: SuppressedError = {
      message: error.message,
      stack: error.stack,
      componentStack: info.componentStack ?? undefined,
      renderKey: this.props.renderKey,
      timestamp: Date.now(),
    };

    const errors = window.__suppressedRenderErrors ??= [];
    errors.push(entry);

    console.error(
      '[StreamSafe] Suppressed render error (%d total):',
      errors.length,
      error.message,
    );

    // Suppressed in the UI, but still reported via the single client reporting path.
    reportClientError(error, {
      source: 'render',
      componentStack: info.componentStack ?? undefined,
    });
  }

  render() {
    if (this.state.hasError) {
      return this.props.fallback ?? null;
    }
    return this.props.children;
  }
}
