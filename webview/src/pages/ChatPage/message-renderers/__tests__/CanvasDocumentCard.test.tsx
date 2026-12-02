import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';
import { LoadedMessageType } from '@/dto/common';
import type { LoadedMessageDto, NativeToolProjection } from '@/types';

const bridge = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send: bridge.send, subscribe: () => () => {} }),
}));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContextOrNull: () => ({ currentSessionId: 's1', workingDirectory: '/repo', sessions: [] }),
}));

import { CanvasDocumentCard } from '../CanvasDocumentCard';
import { canvasCardFacts } from '../canvasCard';
import { groupStepRuns } from '../../groupStepRuns';
import { closePanels, openPanel } from '../../panels/panelState';
import { resetCanvasFocus, useCanvasFocus } from '../../panels/canvasStore';

const tool = (over: Partial<NativeToolProjection> = {}): NativeToolProjection => ({
  toolCallId: 't1',
  name: 'canvas_write',
  arguments: { title: 'Landing page', kind: 'html', content: '<h1>x</h1>' },
  result: { status: 'saved', id: 'c2', title: 'Landing page', kind: 'html', version: 3, bytes: 10 },
  status: 'done',
  ...over,
});

beforeEach(() => {
  bridge.send.mockReset();
  bridge.send.mockResolvedValue({ path: '/tmp/landing-page-c2.html' });
  resetCanvasFocus();
});

afterEach(() => {
  act(() => closePanels());
});

describe('what a canvas call is drawn as', () => {
  it('is the saved document once it finished, and an ordinary step before that or when it failed', () => {
    expect(canvasCardFacts(tool())).toEqual({ id: 'c2', title: 'Landing page', kind: 'html', version: 3 });
    // An edit's result names the document; an older journal's result without a title falls back to the call.
    expect(canvasCardFacts(tool({ name: 'canvas_edit', arguments: { id: 'c2' }, result: JSON.stringify({ status: 'saved', id: 'c2', version: 4 }) })))
      .toEqual({ id: 'c2', title: '', kind: 'markdown', version: 4 });
    expect(canvasCardFacts(tool({ status: 'running', result: undefined }))).toBeNull();
    expect(canvasCardFacts(tool({ status: 'error', isError: true, result: { error: 'no' } }))).toBeNull();
    expect(canvasCardFacts(tool({ name: 'canvas_read' }))).toBeNull();
  });

  it('stands apart from the steps around it', () => {
    const step = (id: string, nativeTool: NativeToolProjection): LoadedMessageDto => ({
      type: LoadedMessageType.Assistant, uuid: id, runtimeId: 'native', nativeTool,
    } as LoadedMessageDto);
    const items = groupStepRuns([
      step('a', { toolCallId: 'a', name: 'read_file', arguments: { path: 'a.ts' }, status: 'done', result: 'x' }),
      step('b', { toolCallId: 'b', name: 'read_file', arguments: { path: 'b.ts' }, status: 'done', result: 'x' }),
      step('c', tool()),
    ]);
    expect(items.map((item) => item.kind)).toEqual(['steps', 'message']);
  });
});

function Focus() {
  const focus = useCanvasFocus();
  return <span data-testid="focus">{focus ? `${focus.sessionId}/${focus.canvasId}` : ''}</span>;
}

describe('the canvas card in the conversation', () => {
  it('opens the Canvas tab on its document, and an HTML page in the browser', async () => {
    render(<><Focus /><CanvasDocumentCard facts={{ id: 'c2', title: 'Landing page', kind: 'html', version: 3 }} /></>);
    expect(screen.getByText('Landing page')).toBeTruthy();
    expect(screen.getByText('HTML page · version 3')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Open' }));
    expect(openPanel()).toBe('canvas');
    expect(screen.getByTestId('focus').textContent).toBe('s1/c2');

    fireEvent.click(screen.getByRole('button', { name: 'Open in browser' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.OPEN_CANVAS_IN_BROWSER, {
      workingDir: '/repo', sessionId: 's1', id: 'c2',
    }));
  });

  it('offers no browser for a document that is not a page', () => {
    render(<CanvasDocumentCard facts={{ id: 'c1', title: '', kind: 'code', version: 1 }} />);
    expect(screen.getByText('Untitled')).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Open in browser' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Open Untitled on the canvas' }));
    expect(openPanel()).toBe('canvas');
  });
});
