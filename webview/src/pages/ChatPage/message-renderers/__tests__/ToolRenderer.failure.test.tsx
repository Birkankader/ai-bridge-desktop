import {afterEach, beforeEach, describe, expect, it, vi} from 'vitest';
import {cleanup, fireEvent, render, screen, waitFor} from '@testing-library/react';
import {ToolRenderer} from '../ToolRenderer';
import {ContentBlockType, ToolUseBlockDto} from '@/dto/message/ContentBlockDto';
import type {LoadedMessageDto} from '@/types';
import {buildUserDeclinedContent} from '@/shared';

const renderer = vi.hoisted(() => ({fails: true, render: vi.fn(), execute: vi.fn()}));
vi.mock('../ToolRenderers', () => ({
    ToolRendererMap: new Map([['TestTool', function FailingToolView() {
        renderer.render();
        if (renderer.fails) throw new Error('Malformed tool details');
        return <div>Rendered tool details</div>;
    }]]),
}));
vi.mock('../ToolRenderers/Mcp/Generic', () => ({GenericMcpRenderer: () => { throw new Error('Malformed MCP details'); }}));
vi.mock('@/adapters', () => ({getAdapter: () => ({openFile: vi.fn(), sendMessage: renderer.execute})}));
vi.mock('@/contexts/SessionContext', () => ({useSessionContext: () => ({workingDirectory: '/repo'})}));
vi.mock('@/api/errorReporting', () => ({reportClientError: vi.fn()}));
// Keep unrelated renderer/settings barrels from creating the real API singleton
// (and its bridge) while testing only the tool fallback and shared wrapper.
vi.mock('@/pages/ChatPage/message-renderers', () => ({ContextPills: () => null}));
vi.mock('@/contexts/SettingsContext', () => ({useSettingsOrNull: () => null}));

function result(content: unknown, isError = false): LoadedMessageDto {
    return {message: {content: [{type: ContentBlockType.ToolResult, tool_use_id: 'call-1', content, is_error: isError}]}} as LoadedMessageDto;
}

function tool(toolResult?: LoadedMessageDto, input: Record<string, unknown> = {}): ToolUseBlockDto {
    return Object.assign(new ToolUseBlockDto(), {id: 'call-1', name: 'TestTool', input, tool_result: toolResult});
}

/**
 * A tool call is a compact step that opens to the renderer's detail, which is
 * what these tests are about. Failed and declined calls open by themselves; the
 * rest are opened here, the way a reader would.
 */
function renderStep(ui: React.ReactElement) {
    const view = render(ui);
    const toggle = view.container.querySelector<HTMLButtonElement>('[data-tool-step] > button[aria-expanded="false"]');
    if (toggle) fireEvent.click(toggle);
    return view;
}

const expectedErrors = new Set(['Malformed tool details', 'Malformed MCP details']);
function silenceExpectedError(event: ErrorEvent) {
    // jsdom otherwise writes each intentionally thrown render error directly to
    // stderr before React's boundary handles it. Leave unexpected errors visible.
    if (event.error instanceof Error && expectedErrors.has(event.error.message)) event.preventDefault();
}

beforeEach(() => {
    renderer.fails = true;
    renderer.render.mockClear();
    renderer.execute.mockClear();
    window.addEventListener('error', silenceExpectedError);
    const originalError = console.error;
    vi.spyOn(console, 'error').mockImplementation((...args: unknown[]) => {
        if (typeof args[0] === 'string' && /^The above error occurred in the <(?:FailingToolView|GenericMcpRenderer)> component:/.test(args[0])) return;
        if (args[0] === '[StreamSafe] Suppressed render error (%d total):' && expectedErrors.has(String(args[2]))) return;
        originalError(...args);
    });
    Object.defineProperty(navigator, 'clipboard', {configurable: true, value: {writeText: vi.fn().mockResolvedValue(undefined)}});
});
afterEach(() => {
    cleanup();
    window.removeEventListener('error', silenceExpectedError);
    vi.restoreAllMocks();
});

describe('tool renderer failure recovery', () => {
    it.each<[LoadedMessageDto | undefined, boolean, string]>([
        [result('finished'), false, 'Completed'],
        [result('tool failed', true), false, 'Tool reported an error'],
        [result(buildUserDeclinedContent(), true), false, 'Declined'],
        [undefined, true, 'In progress'],
        [undefined, false, 'No result received'],
    ])('keeps the tool name and execution status (%s, %s)', (output, streaming, status) => {
        renderStep(<ToolRenderer toolUse={tool(output)} message={{isStreaming: streaming} as LoadedMessageDto} />);
        // The name is on the step's line and again in the detail the failure fallback draws.
        expect(screen.getAllByText('TestTool')).toHaveLength(2);
        // A declined call also says so on the step's line, so the word can appear twice.
        expect(screen.getAllByText(status).length).toBeGreaterThan(0);
        expect(screen.getByText(/will not run the tool again/)).toBeInTheDocument();
        if (!output) expect(screen.queryByRole('button', {name: 'Show raw result'})).not.toBeInTheDocument();
    });

    it('reveals raw output as text, and copies the complete result', async () => {
        const raw = '<script>raw output</script>\n' + 'x'.repeat(40_000);
        const {container} = renderStep(<ToolRenderer toolUse={tool(result(raw))} />);
        expect(screen.queryByLabelText('Raw tool result')).not.toBeInTheDocument();
        fireEvent.click(screen.getByRole('button', {name: 'Show raw result'}));
        expect(screen.getByLabelText('Raw tool result').textContent).toBe(raw.slice(0, 32_000));
        expect(container.querySelector('script')).toBeNull();
        expect(screen.getByText(/Preview shortened/)).toBeInTheDocument();
        fireEvent.click(screen.getByRole('button', {name: 'Copy full result'}));
        await waitFor(() => expect(screen.getByText('Result copied.')).toBeInTheDocument());
        expect(navigator.clipboard.writeText).toHaveBeenCalledWith(raw);
    });

    it('retries when a new result arrives even though the input is unchanged', () => {
        const input = {path: 'file.txt'};
        const {rerender} = renderStep(<ToolRenderer toolUse={tool(result('partial'), input)} />);
        renderer.fails = false;
        rerender(<ToolRenderer toolUse={tool(result('complete'), input)} />);
        expect(screen.getByText('Rendered tool details')).toBeInTheDocument();
        expect(screen.queryByRole('button', {name: 'Retry view'})).not.toBeInTheDocument();
    });

    it('does not retry unchanged failing data until the user retries the view', () => {
        const call = tool(result('complete'));
        const {rerender} = renderStep(<ToolRenderer toolUse={call} />);
        const rendersAfterFailure = renderer.render.mock.calls.length;
        rerender(<ToolRenderer toolUse={call} />);
        expect(renderer.render).toHaveBeenCalledTimes(rendersAfterFailure);
        renderer.fails = false;
        fireEvent.click(screen.getByRole('button', {name: 'Retry view'}));
        expect(screen.getByText('Rendered tool details')).toBeInTheDocument();
        expect(renderer.execute).not.toHaveBeenCalled();
    });

    it('recovers when partial streamed input changes', () => {
        const message = {isStreaming: true} as LoadedMessageDto;
        const {rerender} = renderStep(<ToolRenderer toolUse={tool(undefined, {})} message={message} />);
        renderer.fails = false;
        rerender(<ToolRenderer toolUse={tool(undefined, {path: 'ready.txt'})} message={message} />);
        expect(screen.getByText('Rendered tool details')).toBeInTheDocument();
    });

    it('does not serialize large input or a collapsed raw result to generate a retry key', () => {
        const toJSON = vi.fn(() => ({huge: 'x'.repeat(100_000)}));
        renderStep(<ToolRenderer toolUse={tool(result({toJSON}), {toJSON})} />);
        expect(toJSON).not.toHaveBeenCalled();
        fireEvent.click(screen.getByRole('button', {name: 'Show raw result'}));
        expect(toJSON).toHaveBeenCalledTimes(1);
        expect(screen.getByText(/Preview shortened/)).toBeInTheDocument();
        expect(screen.getByLabelText('Raw tool result').textContent).toHaveLength(32_000);
    });

    it('does not label an exactly fitting structured result as shortened', () => {
        // {"text":""} is eleven characters; its JSON fits the preview exactly.
        renderStep(<ToolRenderer toolUse={tool(result({text: 'x'.repeat(32_000 - 11)}))} />);
        fireEvent.click(screen.getByRole('button', {name: 'Show raw result'}));
        expect(screen.getByLabelText('Raw tool result').textContent).toHaveLength(32_000);
        expect(screen.queryByText(/Preview shortened/)).not.toBeInTheDocument();
    });

    it('uses the same fallback for a generic MCP renderer failure', () => {
        renderStep(<ToolRenderer toolUse={{...tool(result('MCP output')), name: 'mcp__example__read'}} />);
        expect(screen.getByText('mcp__example__read')).toBeInTheDocument();
        expect(screen.getByRole('button', {name: 'Show raw result'})).toBeInTheDocument();
    });

    it('reports clipboard failure without claiming the result was copied', async () => {
        vi.mocked(navigator.clipboard.writeText).mockRejectedValue(new Error('Clipboard unavailable'));
        renderStep(<ToolRenderer toolUse={tool(result('output'))} />);
        fireEvent.click(screen.getByRole('button', {name: 'Copy full result'}));
        await waitFor(() => expect(screen.getByText(/Could not copy the result/)).toBeInTheDocument());
        expect(screen.queryByText('Result copied.')).not.toBeInTheDocument();
    });

    it('keeps malformed result blocks inside the fallback instead of crashing its status provider', () => {
        renderStep(<ToolRenderer toolUse={tool(result([null, {type: 'text', text: 'remaining output'}]))} />);
        expect(screen.getAllByText('TestTool')).toHaveLength(2);
        fireEvent.click(screen.getByRole('button', {name: 'Show raw result'}));
        expect(screen.getByLabelText('Raw tool result')).toHaveTextContent('remaining output');
    });

    it('keeps the fallback usable when the result cannot be serialized', async () => {
        const cyclic: Record<string, unknown> = {};
        cyclic.self = cyclic;
        renderStep(<ToolRenderer toolUse={tool(result(cyclic))} />);
        fireEvent.click(screen.getByRole('button', {name: 'Show raw result'}));
        expect(screen.getByText('This result could not be displayed as text.')).toBeInTheDocument();
        fireEvent.click(screen.getByRole('button', {name: 'Copy full result'}));
        await waitFor(() => expect(screen.getByText(/Could not copy the result/)).toBeInTheDocument());
        expect(navigator.clipboard.writeText).not.toHaveBeenCalled();
        expect(screen.getByRole('button', {name: 'Retry view'})).toBeInTheDocument();
    });
});
