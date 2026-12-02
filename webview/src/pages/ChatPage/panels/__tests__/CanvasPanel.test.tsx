import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({
  send: vi.fn(),
  handlers: new Map<string, Array<(message: { payload?: unknown }) => void>>(),
}));
const harness = vi.hoisted(() => ({ value: 'native' as string }));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({
    send: bridge.send,
    subscribe: (type: string, handler: (message: { payload?: unknown }) => void) => {
      const list = bridge.handlers.get(type) ?? [];
      list.push(handler);
      bridge.handlers.set(type, list);
      return () => bridge.handlers.set(type, (bridge.handlers.get(type) ?? []).filter((one) => one !== handler));
    },
  }),
}));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContextOrNull: () => ({ currentSessionId: 's1', workingDirectory: '/repo', sessions: [] }),
}));
vi.mock('@/hooks/useChatHarness', () => ({ useChatHarness: () => harness.value }));
vi.mock('../../performance/MessageMarkdown', () => ({
  MessageMarkdown: ({ content }: { content: string }) => <div data-testid="markdown">{content}</div>,
}));

import { CanvasPanel, CanvasWatcher } from '../CanvasPanel';
import { canvasSelectionForComposer, codeAsMarkdown, resetCanvasFocus } from '../canvasStore';
import { openPanel, setPanelOpen, closePanels } from '../panelState';

const emit = (type: string, payload: unknown) => {
  for (const handler of bridge.handlers.get(type) ?? []) handler({ payload });
};

/** An engine event as the core sends it. */
const engine = (sessionId: string, event: Record<string, unknown>) => ({
  schemaVersion: 1, runtimeId: 'native', sessionId, runId: 'r1', seq: 7, timestamp: '2026-12-02T10:00:00Z', event,
});

let documents: Array<Record<string, unknown>>;

beforeEach(() => {
  harness.value = 'native';
  resetCanvasFocus();
  bridge.handlers.clear();
  documents = [
    { id: 'c1', title: 'Plan', kind: 'markdown', content: '# Plan', version: 2, seenVersion: 2, updatedBy: 'agent', history: [{ version: 1, bytes: 3, updatedBy: 'agent' }] },
    { id: 'c2', title: 'Script', kind: 'code', language: 'python', content: 'print(1)', version: 1, seenVersion: 1, updatedBy: 'agent', history: [] },
  ];
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string, payload: Record<string, unknown>) => {
    if (type === MessageType.GET_CANVAS) return { documents };
    if (type === MessageType.SAVE_CANVAS) return { document: { ...documents[0], ...payload, id: payload.id ?? 'c3' } };
    if (type === MessageType.RESTORE_CANVAS_VERSION) return { document: documents[0] };
    if (type === MessageType.OPEN_CANVAS_IN_BROWSER) return { path: '/tmp/page.html' };
    throw new Error(`unexpected ${type}`);
  });
});

afterEach(() => {
  act(() => closePanels());
});

describe('the Canvas tab', () => {
  it('shows the newest document, switches to the one the agent just wrote and saves an edit from its version', async () => {
    setPanelOpen('canvas', true);
    render(<><CanvasWatcher /><CanvasPanel /></>);
    await waitFor(() => expect(screen.getByTestId('markdown').textContent).toBe(codeAsMarkdown('print(1)', 'python')));
    expect(screen.queryByRole('button', { name: 'Open in browser' })).toBeNull();

    act(() => emit(MessageType.ENGINE_EVENT, engine('s1', { type: 'canvas_updated', canvasId: 'c1', title: 'Plan', kind: 'markdown', version: 2, by: 'agent' })));
    await waitFor(() => expect(screen.getByTestId('markdown').textContent).toBe('# Plan'));

    fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Document text' }), { target: { value: '# Plan\n\nmine' } });
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Document text' }), { key: 's', ctrlKey: true });
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.SAVE_CANVAS, {
      workingDir: '/repo', sessionId: 's1', id: 'c1', baseVersion: 2, title: 'Plan', content: '# Plan\n\nmine', kind: 'markdown', language: '',
    }));
  });

  it('opens itself when the agent writes and no other panel is open, and leaves an open panel alone', () => {
    render(<CanvasWatcher />);
    const event = engine('s1', { type: 'canvas_updated', canvasId: 'c1', title: 'Plan', kind: 'markdown', version: 1, by: 'agent' });
    setPanelOpen('terminal', true);
    act(() => emit(MessageType.ENGINE_EVENT, event));
    expect(openPanel()).toBe('terminal');
    closePanels();
    act(() => emit(MessageType.ENGINE_EVENT, { ...event, sessionId: 'other' }));
    expect(openPanel()).toBeNull();
    act(() => emit(MessageType.ENGINE_EVENT, event));
    expect(openPanel()).toBe('canvas');
  });

  it('opens an HTML page in the browser, and offers that only for a page', async () => {
    documents = [
      { id: 'c3', title: 'Page', kind: 'html', content: '<h1>Hi</h1>', version: 1, seenVersion: 1, updatedBy: 'agent', history: [] },
    ];
    setPanelOpen('canvas', true);
    render(<CanvasPanel />);
    fireEvent.click(await screen.findByRole('button', { name: 'Open in browser' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.OPEN_CANVAS_IN_BROWSER, { workingDir: '/repo', sessionId: 's1', id: 'c3' }));
  });

  it('says the canvas is the built-in agent\'s in a chat with another agent', async () => {
    harness.value = 'claude';
    setPanelOpen('canvas', true);
    render(<CanvasPanel />);
    expect(await screen.findByText('The canvas is for chats with the built-in agent.')).toBeTruthy();
    expect(bridge.send).not.toHaveBeenCalled();
  });
});

describe('canvas helpers', () => {
  it('names the document and version of a quoted part, and fences code past its own backticks', () => {
    expect(canvasSelectionForComposer({ id: 'c1', title: 'Plan', version: 3 }, 'line one\nline two')).toBe(
      'On the canvas, document "Plan" (id c1, version 3), this part:\n> line one\n> line two\n\n',
    );
    expect(codeAsMarkdown('a ```` b', 'md')).toBe('`````md\na ```` b\n`````');
  });
});
