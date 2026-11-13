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
  /** Immutable input/output references; compared shallowly without serializing payloads. */
  resetKeys?: readonly unknown[];
  fallback?: ReactNode | ((retry: () => void, error: Error | null) => ReactNode);
}

interface State {
  hasError: boolean;
  error: Error | null;
  renderKey: string | number;
  resetKeys?: readonly unknown[];
}

function sameKeys(previous: readonly unknown[] = [], next: readonly unknown[] = []): boolean {
  return previous.length === next.length && previous.every((value, index) => Object.is(value, next[index]));
}

export class StreamSafeErrorBoundary extends Component<Props, State> {
  constructor(props: Props) {
    super(props);
    this.state = { hasError: false, error: null, renderKey: props.renderKey, resetKeys: props.resetKeys };
  }

  static getDerivedStateFromError(error: Error): Partial<State> {
    return { hasError: true, error };
  }

  static getDerivedStateFromProps(props: Props, state: State): Partial<State> | null {
    // Remember the current data BEFORE a child renders, including renders that
    // fail. An unchanged failing payload must not start a retry loop.
    if (props.renderKey !== state.renderKey || !sameKeys(state.resetKeys, props.resetKeys)) {
      return { hasError: false, error: null, renderKey: props.renderKey, resetKeys: props.resetKeys };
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
    // Partial streamed inputs can fail repeatedly before settling. Diagnostics
    // must not retain an unbounded history of stacks throughout a long session.
    if (errors.length > 50) errors.splice(0, errors.length - 50);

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

  private retry = () => this.setState({ hasError: false, error: null });

  render() {
    if (this.state.hasError) {
      return typeof this.props.fallback === 'function'
        ? this.props.fallback(this.retry, this.state.error)
        : this.props.fallback ?? null;
    }
    return this.props.children;
  }
}
