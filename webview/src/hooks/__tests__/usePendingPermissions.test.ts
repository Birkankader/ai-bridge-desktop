import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { usePendingPermissions } from '../usePendingPermissions';
import { MessageType } from '@/shared';

// ---------------------------------------------------------------------------
// Mock bridge
// ---------------------------------------------------------------------------

type BridgeHandler = (msg: { type: string; payload: unknown }) => void;

function createMockBridge() {
  const handlers = new Map<string, Set<BridgeHandler>>();

  const bridge = {
    isConnected: true,
    send: vi.fn().mockResolvedValue(undefined),
    subscribe: vi.fn((type: string, handler: BridgeHandler) => {
      if (!handlers.has(type)) handlers.set(type, new Set());
      handlers.get(type)!.add(handler);
      return () => {
        handlers.get(type)?.delete(handler);
      };
    }),
    request: vi.fn().mockResolvedValue(undefined),
  };

  const emit = (type: string, payload: unknown) => {
    const msg = { type, payload };
    handlers.get(type)?.forEach(h => h(msg));
  };

  return { bridge, emit };
}

// ---------------------------------------------------------------------------
// Mocks for context hooks and BridgeClient singleton
// ---------------------------------------------------------------------------

const mockDeny = vi.fn().mockResolvedValue(undefined);
const mockApprove = vi.fn().mockResolvedValue(undefined);
let mockSessionId = 'session-1';

const mockApi = {
  tools: {
    deny: mockDeny,
    approve: mockApprove,
  },
};

vi.mock('@/contexts/ApiContext', () => ({
  useApi: () => mockApi,
}));

vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: mockSessionId }),
}));

let mockBridge: ReturnType<typeof createMockBridge>['bridge'];
let mockEmit: ReturnType<typeof createMockBridge>['emit'];

vi.mock('@/api/bridge/BridgeClient', () => ({
  getBridgeClient: () => mockBridge,
}));

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/** Emit a CLI_EVENT control_request for a Bash tool. */
function emitBashRequest(
  emit: typeof mockEmit,
  opts: { controlRequestId?: string; toolUseId?: string; command?: string } = {},
) {
  const {
    controlRequestId = 'ctrl-1',
    toolUseId = 'tool-1',
    command = 'ls -la',
  } = opts;

  emit(MessageType.CLI_EVENT, {
    type: 'control_request',
    request_id: controlRequestId,
    request: {
      subtype: 'can_use_tool',
      tool_name: 'Bash',
      tool_use_id: toolUseId,
      input: { command },
    },
  });
}

/** Emit a CLI_EVENT control_request for a PowerShell tool. */
function emitPowerShellRequest(
  emit: typeof mockEmit,
  opts: { controlRequestId?: string; toolUseId?: string; command?: string } = {},
) {
  const {
    controlRequestId = 'ctrl-ps',
    toolUseId = 'tool-ps',
    command = 'Get-ChildItem',
  } = opts;

  emit(MessageType.CLI_EVENT, {
    type: 'control_request',
    request_id: controlRequestId,
    request: {
      subtype: 'can_use_tool',
      tool_name: 'PowerShell',
      tool_use_id: toolUseId,
      input: { command },
    },
  });
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

describe('usePendingPermissions', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockSessionId = 'session-1';
    mockApprove.mockReset().mockResolvedValue({ status: 'resolved' });
    mockDeny.mockReset().mockResolvedValue({ status: 'resolved' });
    const mock = createMockBridge();
    mockBridge = mock.bridge;
    mockEmit = mock.emit;
  });

  describe('deny with reason', () => {
    it('passes reason to api.tools.deny when deny is called with a reason', () => {
      const { result } = renderHook(() => usePendingPermissions());

      // Inject a pending request via bridge
      act(() => {
        emitBashRequest(mockEmit, {
          controlRequestId: 'ctrl-1',
          toolUseId: 'tool-1',
        });
      });

      expect(result.current.pending).not.toBeNull();

      act(() => {
        result.current.deny('ctrl-1', 'Please use echo instead');
      });

      expect(mockDeny).toHaveBeenCalledTimes(1);
      expect(mockDeny).toHaveBeenCalledWith(
        'tool-1',
        'ctrl-1',
        'Please use echo instead',
        'session-1',
      );
    });

    it('passes reason correctly when reason contains special characters', () => {
      const { result } = renderHook(() => usePendingPermissions());

      act(() => {
        emitBashRequest(mockEmit, {
          controlRequestId: 'ctrl-2',
          toolUseId: 'tool-2',
        });
      });

      const specialReason = 'Use `git diff` instead of rm -rf /';

      act(() => {
        result.current.deny('ctrl-2', specialReason);
      });

      expect(mockDeny).toHaveBeenCalledWith('tool-2', 'ctrl-2', specialReason, 'session-1');
    });

    it('forwards a multiline reason to api.tools.deny', () => {
      const { result } = renderHook(() => usePendingPermissions());

      act(() => {
        emitBashRequest(mockEmit, {
          controlRequestId: 'ctrl-3',
          toolUseId: 'tool-3',
        });
      });

      const multilineReason = 'line1\nline2\nline3';

      act(() => {
        result.current.deny('ctrl-3', multilineReason);
      });

      expect(mockDeny).toHaveBeenCalledWith('tool-3', 'ctrl-3', multilineReason, 'session-1');
    });
  });

  describe('deny without reason (existing behavior preserved)', () => {
    it('calls api.tools.deny without passing a truthy reason when no reason is provided', () => {
      const { result } = renderHook(() => usePendingPermissions());

      act(() => {
        emitBashRequest(mockEmit, {
          controlRequestId: 'ctrl-no-reason',
          toolUseId: 'tool-no-reason',
        });
      });

      act(() => {
        result.current.deny('ctrl-no-reason');
      });

      expect(mockDeny).toHaveBeenCalledTimes(1);
      const [, , reasonArg] = mockDeny.mock.calls[0];
      // When no reason is given, the reason argument must be falsy (undefined or absent)
      expect(reasonArg).toBeFalsy();
    });

    it('removes the request from pending after deny is acknowledged', async () => {
      const { result } = renderHook(() => usePendingPermissions());

      act(() => {
        emitBashRequest(mockEmit, {
          controlRequestId: 'ctrl-rm',
          toolUseId: 'tool-rm',
        });
      });

      expect(result.current.pending).not.toBeNull();

      await act(async () => { await result.current.deny('ctrl-rm'); });

      expect(result.current.pending).toBeNull();
    });
  });

  describe('type signature: deny(controlRequestId, reason?)', () => {
    it('deny function signature accepts an optional second string parameter', () => {
      const { result } = renderHook(() => usePendingPermissions());

      // The deny function must accept (controlRequestId: string, reason?: string)
      // This assertion verifies the TypeScript-level API via runtime call.
      act(() => {
        emitBashRequest(mockEmit, { controlRequestId: 'sig-test', toolUseId: 'sig-tool' });
      });

      // Call with explicit reason — must not throw
      expect(() => {
        act(() => {
          result.current.deny('sig-test', 'some reason');
        });
      }).not.toThrow();
    });
  });

  describe('PowerShell tool', () => {
    it('treats PowerShell as a pending permission with high risk and command description', () => {
      const { result } = renderHook(() => usePendingPermissions());

      act(() => {
        emitPowerShellRequest(mockEmit, {
          controlRequestId: 'ctrl-ps-1',
          toolUseId: 'tool-ps-1',
          command: 'Get-Process | Where-Object CPU -gt 100',
        });
      });

      expect(result.current.pending).not.toBeNull();
      expect(result.current.pending?.toolName).toBe('PowerShell');
      expect(result.current.pending?.riskLevel).toBe('high');
      expect(result.current.pending?.description).toBe(
        'Execute: Get-Process | Where-Object CPU -gt 100',
      );
    });
  });

  describe('UsePendingPermissionsReturn interface', () => {
    it('deny property on the returned object accepts two arguments', () => {
      const { result } = renderHook(() => usePendingPermissions());

      act(() => {
        emitBashRequest(mockEmit, { controlRequestId: 'iface-ctrl', toolUseId: 'iface-tool' });
      });

      // Verify the function accepts two args without error
      let error: unknown;
      act(() => {
        try {
          result.current.deny('iface-ctrl', 'a reason');
        } catch (e) {
          error = e;
        }
      });

      expect(error).toBeUndefined();
      expect(mockDeny).toHaveBeenCalledWith('iface-tool', 'iface-ctrl', 'a reason', 'session-1');
    });
  });
});


describe('permission lifecycle across conversations and delivery failures', () => {
  beforeEach(() => {
    mockSessionId = 'session-1';
    const mock = createMockBridge(); mockBridge = mock.bridge; mockEmit = mock.emit;
    mockApprove.mockReset().mockResolvedValue({ status: 'resolved' });
  });
  it('hides another session question and restores it when returning', () => {
    const { result, rerender } = renderHook(() => usePendingPermissions());
    act(() => emitBashRequest(mockEmit));
    expect(result.current.pending?.controlRequestId).toBe('ctrl-1');
    mockSessionId = 'session-2'; rerender();
    expect(result.current.pending).toBeNull();
    mockSessionId = 'session-1'; rerender();
    expect(result.current.pending?.controlRequestId).toBe('ctrl-1');
  });
  it('keeps a question during delivery, prevents double answers and allows retry after failure', async () => {
    let reject!: (error: Error) => void;
    mockApprove.mockReturnValueOnce(new Promise((_, no) => { reject = no; }));
    const { result } = renderHook(() => usePendingPermissions());
    act(() => emitBashRequest(mockEmit));
    let response!: Promise<boolean>;
    act(() => { response = result.current.approve('ctrl-1'); });
    expect(result.current.pending?.status).toBe('sending');
    await act(async () => { expect(await result.current.approve('ctrl-1')).toBe(false); });
    expect(mockApprove).toHaveBeenCalledTimes(1);
    await act(async () => { reject(new Error('Disconnected')); await response; });
    expect(result.current.pending?.error).toBeTruthy();
    await act(async () => { await result.current.approve('ctrl-1'); });
    expect(result.current.pending).toBeNull();
  });
  it('keeps a held question answerable and its review link available', async () => {
    mockApprove.mockResolvedValueOnce({ status: 'held' });
    const { result } = renderHook(() => usePendingPermissions());
    act(() => emitBashRequest(mockEmit));
    await act(async () => { expect(await result.current.approve('ctrl-1')).toBe(false); });
    expect(result.current.pending).toMatchObject({ controlRequestId: 'ctrl-1', status: 'held', toolUseId: 'tool-1' });
    await act(async () => { await result.current.approve('ctrl-1'); });
    expect(result.current.pending).toBeNull();
  });
  it('reconciles pending questions with the backend snapshot on revisit', () => {
    const { result } = renderHook(() => usePendingPermissions());
    act(() => emitBashRequest(mockEmit));
    act(() => mockEmit(MessageType.SESSION_LOADED, { sessionId: 'session-1', pendingControlRequests: [] }));
    expect(result.current.pending).toBeNull();
    act(() => mockEmit(MessageType.SESSION_LOADED, { sessionId: 'session-1', pendingControlRequests: [{
      type: 'control_request', request_id: 'restored', request: { subtype: 'can_use_tool', tool_name: 'Bash', tool_use_id: 'tool', input: {} },
    }] }));
    expect(result.current.pending?.controlRequestId).toBe('restored');
  });
});

describe('native permission IPC', () => {
  const frame = (event: Record<string, unknown>, runId = 'native-run') => ({ schemaVersion: 1, runtimeId: 'native',
    sessionId: 'session-1', runId, seq: 1, timestamp: '2026-10-28T12:00:00Z', event });
  const request = () => frame({ type: 'permission_requested', requestId: 'native-request', toolCallId: 'native-tool',
    name: 'run_command', arguments: { command: 'npm test' },
    preview: { shell: 'C:\\Windows\\System32\\cmd.exe', command: 'npm test', cwd: 'D:\\project' } });
  beforeEach(() => {
    vi.clearAllMocks(); mockSessionId = 'session-1';
    const mock = createMockBridge(); mockBridge = mock.bridge; mockEmit = mock.emit;
  });
  it('sends exact run-bound approval without replacing arguments or granting future approvals', async () => {
    const { result } = renderHook(() => usePendingPermissions());
    act(() => mockEmit(MessageType.ENGINE_EVENT, request()));
    expect(result.current.pending?.nativePreview).toMatchObject({ cwd: 'D:\\project', command: 'npm test' });
    expect(result.current.pending?.riskLevel).toBe('high');
    await act(async () => { expect(await result.current.approve('native-request')).toBe(true); });
    expect(mockBridge.request).toHaveBeenCalledWith(MessageType.TOOL_RESPONSE, {
      sessionId: 'session-1', runId: 'native-run', controlRequestId: 'native-request', toolUseId: 'native-tool', approved: true,
    });
    expect(mockApprove).not.toHaveBeenCalled();
  });
  it('sends a session scope only when the user chooses the session grant', async () => {
    const { result } = renderHook(() => usePendingPermissions());
    act(() => mockEmit(MessageType.ENGINE_EVENT, request()));
    await act(async () => { expect(await result.current.approveForSession('native-request')).toBe(true); });
    expect(mockBridge.request).toHaveBeenCalledWith(MessageType.TOOL_RESPONSE, {
      sessionId: 'session-1', runId: 'native-run', controlRequestId: 'native-request',
      toolUseId: 'native-tool', approved: true, scope: 'session',
    });
  });
  it('sends the always scope only when the user keeps the approval for every chat', async () => {
    const { result } = renderHook(() => usePendingPermissions());
    act(() => mockEmit(MessageType.ENGINE_EVENT, request()));
    await act(async () => { expect(await result.current.approveForEveryChat('native-request')).toBe(true); });
    expect(mockBridge.request).toHaveBeenCalledWith(MessageType.TOOL_RESPONSE, {
      sessionId: 'session-1', runId: 'native-run', controlRequestId: 'native-request',
      toolUseId: 'native-tool', approved: true, scope: 'always',
    });
  });
  it('hands the acknowledgement of a taken answer to its caller, and nothing for a refused one', async () => {
    const offer = () => frame({ type: 'permission_requested', requestId: 'offer-request', toolCallId: 'offer-tool',
      name: 'offer_new_chat', arguments: { title: 'Fix the login page' }, preview: { tool: 'offer_new_chat', title: 'Fix the login page' } });
    const newChat = { content: 'Fix the login page', attachments: [] };
    const onAccepted = vi.fn();
    mockBridge.request.mockResolvedValueOnce({ status: 'error', error: 'Stale run' });
    const { result } = renderHook(() => usePendingPermissions());
    act(() => mockEmit(MessageType.ENGINE_EVENT, offer()));
    expect(result.current.pending?.toolName).toBe('offer_new_chat');
    await act(async () => { expect(await result.current.approve('offer-request', { onAccepted })).toBe(false); });
    expect(onAccepted).not.toHaveBeenCalled();
    mockBridge.request.mockResolvedValueOnce({ status: 'ok', newChat });
    await act(async () => { expect(await result.current.approve('offer-request', { onAccepted })).toBe(true); });
    expect(onAccepted).toHaveBeenCalledExactlyOnceWith({ status: 'ok', newChat });
    expect(result.current.pending).toBeNull();
  });
  it('keeps a rejected stale answer visible and removes it when its run ends', async () => {
    mockBridge.request.mockResolvedValue({ status: 'error', error: 'Stale run' });
    const { result } = renderHook(() => usePendingPermissions());
    act(() => mockEmit(MessageType.ENGINE_EVENT, request()));
    await act(async () => { expect(await result.current.approve('native-request')).toBe(false); });
    expect(result.current.pending?.error).toBeTruthy();
    act(() => mockEmit(MessageType.ENGINE_EVENT, frame({ type: 'turn_ended', status: 'cancelled' })));
    expect(result.current.pending).toBeNull();
  });
  it('restores only active native approvals after reload; old crash records remain nonactionable', () => {
    const { result } = renderHook(() => usePendingPermissions());
    const snapshot = { sessionId: 'session-1', runtimeId: 'native', engineEvents: [request()] };
    act(() => mockEmit(MessageType.SESSION_LOADED, { ...snapshot, nativeRunActive: false }));
    expect(result.current.pending).toBeNull();
    act(() => mockEmit(MessageType.SESSION_LOADED, { ...snapshot, nativeRunActive: true }));
    expect(result.current.pending?.runId).toBe('native-run');
    act(() => mockEmit(MessageType.SESSION_LOADED, { ...snapshot, nativeRunActive: true,
      engineEvents: [request(), frame({ type: 'permission_resolved', requestId: 'native-request', toolCallId: 'native-tool', approved: false })] }));
    expect(result.current.pending).toBeNull();
  });
  it('keeps a waiting native approval when an older page of the journal arrives', () => {
    const { result } = renderHook(() => usePendingPermissions());
    act(() => mockEmit(MessageType.SESSION_LOADED, { sessionId: 'session-1', runtimeId: 'native', nativeRunActive: true, engineEvents: [request()] }));
    expect(result.current.pending?.runId).toBe('native-run');
    act(() => mockEmit(MessageType.SESSION_LOADED, { sessionId: 'session-1', runtimeId: 'native', nativeRunActive: true, prepend: true, engineEvents: [] }));
    expect(result.current.pending?.runId).toBe('native-run');
  });
});
