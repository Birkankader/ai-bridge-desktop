import {afterEach, beforeEach, describe, expect, it, vi} from 'vitest';
import {cleanup, render, screen} from '@testing-library/react';
import {StreamSafeErrorBoundary} from '../StreamSafeErrorBoundary';

vi.mock('@/api/errorReporting', () => ({reportClientError: vi.fn()}));
function Child({fails}: {fails: boolean}) {
    if (fails) throw new Error('Incomplete data');
    return <div>Recovered</div>;
}

function silenceExpectedError(event: ErrorEvent) {
    if (event.error instanceof Error && event.error.message === 'Incomplete data') event.preventDefault();
}

beforeEach(() => {
    window.__suppressedRenderErrors = [];
    window.addEventListener('error', silenceExpectedError);
    const originalError = console.error;
    vi.spyOn(console, 'error').mockImplementation((...args: unknown[]) => {
        if (typeof args[0] === 'string' && args[0].startsWith('The above error occurred in the <Child> component:')) return;
        if (args[0] === '[StreamSafe] Suppressed render error (%d total):' && args[2] === 'Incomplete data') return;
        originalError(...args);
    });
});
afterEach(() => {
    cleanup();
    window.removeEventListener('error', silenceExpectedError);
    vi.restoreAllMocks();
});

describe('StreamSafeErrorBoundary', () => {
    it('keeps legacy renderKey and ReactNode fallback callers working', () => {
        const {rerender} = render(<StreamSafeErrorBoundary renderKey="first" fallback={<p>Unavailable</p>}><Child fails /></StreamSafeErrorBoundary>);
        expect(screen.getByText('Unavailable')).toBeInTheDocument();
        rerender(<StreamSafeErrorBoundary renderKey="next" fallback={<p>Unavailable</p>}><Child fails={false} /></StreamSafeErrorBoundary>);
        expect(screen.getByText('Recovered')).toBeInTheDocument();
    });

    it('hands the error to a fallback function, so it can say what failed', () => {
        render(<StreamSafeErrorBoundary renderKey="one" fallback={(_retry, error) => <p>Failed: {error?.message}</p>}><Child fails /></StreamSafeErrorBoundary>);
        expect(screen.getByText('Failed: Incomplete data')).toBeInTheDocument();
    });

    it('bounds diagnostic history when repeated streamed updates fail', () => {
        const {rerender} = render(<StreamSafeErrorBoundary renderKey={0}><Child fails /></StreamSafeErrorBoundary>);
        for (let key = 1; key < 55; key++) {
            rerender(<StreamSafeErrorBoundary renderKey={key}><Child fails /></StreamSafeErrorBoundary>);
        }
        expect(window.__suppressedRenderErrors).toHaveLength(50);
        expect(window.__suppressedRenderErrors?.[49]?.renderKey).toBe(54);
    });
});
