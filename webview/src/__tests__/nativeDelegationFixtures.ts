import type { EngineEvent, EngineEventEnvelope, NativeProviderProfile, NativeTask, NativeTaskDetail, NativeTaskGroup, NativeTaskUsage } from '@/shared';

/** One named profile as provider events and the task detail carry it (never a credential). */
export const nativeProfile: NativeProviderProfile = {
  id: 'default', name: 'gateway.test',
  protocol: 'openai_chat_completions', endpoint: 'https://gateway.test/v1/chat/completions', model: 'configured-model',
  credentialSource: 'environment', environmentVariable: 'DUMMY_KEY', hasApiKey: true, requestBudget: 100,
  imageInput: false, commandEnv: [],
};

export const nativeUsage: NativeTaskUsage = { requests: 2, knownPromptTokens: 100, knownCompletionTokens: 30, unknownPromptRequests: 1, unknownCompletionRequests: 1 };
export function nativeTask(overrides: Partial<NativeTask> = {}): NativeTask {
  return { taskId: 'child-task-1', rootSessionId: 'root', rootRunId: 'root-run', childSessionId: 'child-session-1', childRunId: 'child-run-1', parentSessionId: 'root', launchToolCallId: 'launch-1', depth: 1,
    title: 'Inspect parser', status: 'waiting_permission', createdAt: '2026-10-28T12:00:00Z', deadlineAt: '2026-10-28T12:10:00Z',
    limits: { maxRequests: 8, maxToolCalls: 32, maxContextJsonBytes: 2_097_152 }, consumed: { requests: 2, toolCalls: 1, contextJsonBytes: 2000 }, usage: nativeUsage, readOnly: false,
    pendingPermission: { requestId: 'permission-1', toolCallId: 'write-1', name: 'write_file', arguments: { path: 'parser.ts', content: 'updated' }, preview: { path: 'parser.ts', before: 'original', after: 'updated' } },
    ...overrides };
}
export function nativeGroup(overrides: Partial<NativeTaskGroup> = {}): NativeTaskGroup {
  return { schemaVersion: 1, rootSessionId: 'root', rootRunId: 'root-run', revision: 5, status: 'waiting', tasks: [nativeTask()], deadlineAt: '2026-10-28T12:30:00Z',
    limits: { maxChildren: 4, maxConcurrentChildren: 2, maxChildRequests: 32, maxChildToolCalls: 128, maxChildContextJsonBytes: 33_554_432 },
    consumed: { children: 1, childRequests: 2, childToolCalls: 1, childContextJsonBytes: 2000 }, parentUsage: nativeUsage, childUsage: nativeUsage,
    totalUsage: { requests: 4, knownPromptTokens: 200, knownCompletionTokens: 60, unknownPromptRequests: 2, unknownCompletionRequests: 2 }, ...overrides };
}
export function nativeEnvelope(seq: number, event: EngineEvent, runId = 'root-run', sessionId = 'root'): EngineEventEnvelope {
  return { schemaVersion: 1, runtimeId: 'native', sessionId, runId, seq, timestamp: '2026-10-28T12:00:00Z', event };
}
export function nativeDetail(task = nativeTask()): NativeTaskDetail {
  return { task, prompt: 'Read parser.ts and report the exact grammar.', context: 'Only the parser is relevant.', roots: ['/workspace'],
    provider: nativeProfile,
    nativeRunActive: true, engineEvents: [nativeEnvelope(1, { type: 'turn_started', messageId: 'child-u', content: 'Independent task' }, task.childRunId, task.childSessionId),
      { ...nativeEnvelope(2, { type: 'assistant_message', messageId: 'child-a', text: 'Found a parser issue.' }, task.childRunId, task.childSessionId),
        provider: { protocol: 'openai_chat_completions', raw: { future_extension: { preserve: true } } } },
      nativeEnvelope(3, { type: 'mcp_response', serverId: 'mcp', configRevision: 'revision', method: 'tools/call', raw: { jsonrpc: '2.0', result: { extension: [1, 2] } } }, task.childRunId, task.childSessionId)] };
}
