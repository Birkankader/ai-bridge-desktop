import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { projectNativeHistory } from '@/hooks/chatStream/nativeProjection';
import type { EngineEventEnvelope } from '@/shared';
import type { LoadedMessageDto } from '@/types';
import { NativeEventsDialog } from '@/components/ConversationTools/NativeEventsDialog';
import { NativeSafetyNotices } from '../NativeMcpNotices';
import { nativeTask } from '@/__tests__/nativeDelegationFixtures';

const state = vi.hoisted(() => ({ messages: [] as LoadedMessageDto[] }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamMessages: () => state.messages, useChatStreamContext: () => ({ hasMoreOlder: false }) }));
afterEach(cleanup);
function frame(seq: number, event: EngineEventEnvelope['event']): EngineEventEnvelope {
  return { schemaVersion: 1, runtimeId: 'native', sessionId: 's', runId: 'run', seq, timestamp: '2026-10-28T12:00:00Z', event };
}
/** The notices as a delegated task's details draw them; the chat itself no longer does. */
function NativeMcpNotices() {
  return <NativeSafetyNotices events={state.messages.flatMap(message => message.nativeEvents ?? [])} />;
}
describe('native MCP journal and outcomes', () => {
  it('pins the original child checkpoint recovery notice as status without calling it uncertain', () => {
    const notice = frame(12, { type: 'delegation_child_notice', taskId: 'child-task', childSessionId: 'child-session', childRunId: 'child-run', sourceSeq: 10, sourceEventSha256: 'original-hash', message: 'Child files restored: parser.ts. The transcript remains intact. Inspect the restored files before acting.' });
    state.messages = projectNativeHistory([notice]);
    render(<NativeMcpNotices />);
    expect(screen.getByRole('status')).toHaveTextContent("About the subtask's files");
    expect(screen.getByRole('status')).toHaveTextContent('Child files restored: parser.ts. The transcript remains intact. Inspect the restored files before acting.');
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    expect(state.messages.flatMap(message => message.nativeEvents ?? [])).toEqual([notice]);
  });
  it('shows recovered receipts as historical data for a new turn without replay controls or invented provider messages', () => {
    const task = nativeTask({ rootSessionId: 's', parentSessionId: 's', rootRunId: 'previous-run', status: 'completed', pendingPermission: undefined,
      result: { receiptId: 'receipt', text: 'The saved child report.', truncated: false, totalBytes: 23, nextOffset: null, sha256: 'hash', sourceHeadSeq: 8, sourceJournalSha256: 'journal-hash', inspectionRequired: false } });
    const recovered = frame(13, { type: 'delegation_recovered_results', sourceRootRunId: 'previous-run', receiptIds: ['receipt'], results: [task] });
    state.messages = projectNativeHistory([recovered, recovered]);
    render(<NativeMcpNotices />);
    expect(screen.getByRole('status')).toHaveTextContent('Recovered results from run previous-run');
    expect(screen.getByRole('status')).toHaveTextContent('No subtask was started again and no earlier action was repeated.');
    fireEvent.click(screen.getByText('Inspect parser · Completed'));
    expect(screen.getByText('The saved child report.')).toBeVisible();
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
    expect(state.messages.flatMap(message => message.nativeEvents ?? [])).toEqual([recovered]);
    expect(state.messages.some(message => message.type === 'user' || message.type === 'assistant')).toBe(false);
  });
  it('pins the complete authoritative child uncertainty notice outside summaries after reload', () => {
    state.messages = projectNativeHistory([frame(9, { type: 'delegation_uncertain', taskId: 'child-task', childSessionId: 'child-session', childRunId: 'child-run', sourceSeq: 7, sourceEventSha256: 'hash', message: 'Command was dispatched; its external effects cannot be verified. Inspect transaction 42.' })]);
    render(<NativeMcpNotices />);
    expect(screen.getByRole('alert')).toHaveTextContent('Unknown effects; inspection required');
    expect(screen.getByRole('alert')).toHaveTextContent('child-task · child-session · child-run');
    expect(screen.getByRole('alert')).toHaveTextContent('Command was dispatched; its external effects cannot be verified. Inspect transaction 42.');
  });
  it('shows durable uncertainty outside summaries after reload and never replays', () => {
    const uncertain = frame(3, { type: 'mcp_uncertain', toolCallId: 'call-id', serverId: 'server-id', serverName: 'Payments', originalToolName: 'transfer', configRevision: 'config', message: 'Connection ended after dispatch' });
    state.messages = projectNativeHistory([uncertain]);
    render(<NativeMcpNotices />);
    expect(screen.getByRole('alert')).toHaveTextContent('MCP outcome unknown');
    expect(screen.getByRole('alert')).toHaveTextContent('Payments · transfer · call-id');
    expect(screen.getByText(/will not be replayed automatically/)).toBeVisible();
  });
  it('keeps the complete raw response separate from model output and gives hashed tools meaningful labels', () => {
    const raw = { jsonrpc: '2.0', id: 42, unknownFuture: { preserved: true }, result: { content: [{ type: 'image', data: 'base64-original', mimeType: 'image/png' }], structuredContent: { count: 3 }, isError: true } };
    const events = [
      frame(1, { type: 'toolset_snapshot', toolsetId: 'snapshot', definitions: [], mcp: [{ modelName: 'mcp_hash', serverId: 'server', configRevision: 'r', catalogueRevision: 'c', originalName: 'inspect', inputSchemaSha256: 'h' }] }),
      frame(2, { type: 'tool_call', toolCallId: 'call', name: 'mcp_hash', arguments: {} }),
      frame(3, { type: 'mcp_response', serverId: 'server', configRevision: 'r', catalogueRevision: 'c', toolCallId: 'call', method: 'tools/call', raw }),
      frame(4, { type: 'tool_result', toolCallId: 'call', name: 'mcp_hash', content: 'Tool reported isError=true; 1 nontext block not sent to model', isError: true, outcome: 'completed', mcp: { serverId: 'server', serverName: 'Service', originalToolName: 'inspect', configRevision: 'r' } }),
    ];
    state.messages = projectNativeHistory(events);
    const beforeResult = projectNativeHistory(events.slice(0, 3));
    expect(beforeResult.find(message => message.uuid === 'native-tool:call')?.nativeTool?.name).toBe('inspect · server');
    const card = state.messages.find(message => message.uuid === 'native-tool:call')!;
    expect(card.nativeTool?.name).toBe('Service · inspect');
    expect(card.nativeTool?.status).toBe('error');
    expect(JSON.stringify(card.nativeTool?.result)).not.toContain('base64-original');
    expect(state.messages.flatMap(message => message.nativeEvents ?? [])).toEqual(events);
    render(<NativeEventsDialog onClose={() => {}} />);
    // The complete original records live in the conversation tools now, still whole.
    expect(screen.getByText(/"unknownFuture"/)).toHaveTextContent('base64-original');
    expect(screen.getByText(/not sent as model input/)).toBeVisible();
  });
  it('does not show a server that sat the turn out, and keeps the original record', () => {
    const skipped = frame(2, { type: 'mcp_server_skipped', serverId: 'server-id', serverName: 'Payments', message: 'Native MCP deadline exceeded' });
    const messages = projectNativeHistory([skipped]);
    // Only the journal's own entry, which holds the record for the conversation tools.
    expect(messages.filter(message => !message.nativeEvents)).toEqual([]);
    expect(messages.flatMap(message => message.nativeEvents ?? [])).toEqual([skipped]);
  });
  it('does not show the closing of a run the app did not end, old records included', () => {
    const message = 'The previous run was interrupted. Tool outcomes may be unknown; mutations will not be replayed.';
    const current = frame(2, { type: 'error', code: 'previous_run_interrupted', message });
    const older = frame(3, { type: 'error', message });
    const failed = frame(4, { type: 'error', message: 'Provider returned HTTP 500.' });
    const messages = projectNativeHistory([current, older, failed]);
    expect(messages.filter(row => row.uuid?.startsWith('native-error:')).map(row => row.uuid)).toEqual(['native-error:4']);
    expect(messages.flatMap(row => row.nativeEvents ?? [])).toEqual([current, older, failed]);
  });
  it('does not show a reconnect as a message of its own', () => {
    const reconnected = frame(2, { type: 'mcp_reconnected', serverId: 'server-id', serverName: 'Payments' });
    const messages = projectNativeHistory([reconnected]);
    // Only the journal's own entry, which holds the record for the conversation tools.
    expect(messages.filter(message => !message.nativeEvents)).toEqual([]);
    expect(messages.flatMap(message => message.nativeEvents ?? [])).toEqual([reconnected]);
  });
  it('distinguishes unknown and refused execution from known tool errors', () => {
    for (const [outcome, status] of [['unknown', 'unknown'], ['not_started', 'not_started']] as const) {
      const messages = projectNativeHistory([frame(1, { type: 'tool_result', toolCallId: 'call', name: 'mcp_hash', content: 'Stopped', isError: true, outcome,
        mcp: { serverId: 's', serverName: 'Service', originalToolName: 'update', configRevision: 'r' } })]);
      const card = messages.find(message => message.uuid === 'native-tool:call')!;
      expect(card.nativeTool?.name).toBe('Service · update');
      expect(card.nativeTool?.status).toBe(status);
    }
  });
});
