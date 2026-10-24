import { describe, it, expect, vi, beforeEach } from 'vitest';
import { ToolsApi, AnswerNotDeliveredError } from '../ToolsApi';
import { PermissionType, RiskLevel } from '../../../dto/common';
import { MessageType } from '@/shared';

function createMockBridge() {
  return {
    request: vi.fn().mockResolvedValue(undefined),
    subscribe: vi.fn().mockReturnValue(vi.fn()),
  } as unknown as import('../../bridge/BridgeClient').BridgeClient;
}

describe('ToolsApi', () => {
  let api: ToolsApi;
  let bridge: ReturnType<typeof createMockBridge>;

  beforeEach(() => {
    bridge = createMockBridge();
    api = new ToolsApi(bridge);
  });

  describe('approve()', () => {
    it('should send TOOL_RESPONSE with approved=true', async () => {
      await api.approve('tool-1');
      expect(bridge.request).toHaveBeenCalledWith(MessageType.TOOL_RESPONSE, {
        toolUseId: 'tool-1',
        approved: true,
      });
    });

    it('should include controlRequestId when provided', async () => {
      await api.approve('tool-1', 'ctrl-1');
      expect(bridge.request).toHaveBeenCalledWith(MessageType.TOOL_RESPONSE, {
        toolUseId: 'tool-1',
        approved: true,
        controlRequestId: 'ctrl-1',
      });
    });

    it('should include updatedInput when provided', async () => {
      await api.approve('tool-1', undefined, { command: 'ls -la' });
      expect(bridge.request).toHaveBeenCalledWith(MessageType.TOOL_RESPONSE, {
        toolUseId: 'tool-1',
        approved: true,
        updatedInput: { command: 'ls -la' },
      });
    });
  });

  describe('deny()', () => {
    it('should send TOOL_RESPONSE with approved=false', async () => {
      await api.deny('tool-1');
      expect(bridge.request).toHaveBeenCalledWith(MessageType.TOOL_RESPONSE, {
        toolUseId: 'tool-1',
        approved: false,
      });
    });

    it('should include reason when provided', async () => {
      await api.deny('tool-1', undefined, 'Too dangerous');
      expect(bridge.request).toHaveBeenCalledWith(MessageType.TOOL_RESPONSE, {
        toolUseId: 'tool-1',
        approved: false,
        reason: 'Too dangerous',
      });
    });
  });

  describe('respond()', () => {
    it('should send TOOL_RESPONSE with approved=true and result', async () => {
      await api.respond('tool-1', 'custom result');
      expect(bridge.request).toHaveBeenCalledWith(MessageType.TOOL_RESPONSE, {
        toolUseId: 'tool-1',
        approved: true,
        result: 'custom result',
      });
    });
  });

  describe('openDiff()', () => {
    it('should send OPEN_DIFF with file details', async () => {
      await api.openDiff('/path/file.ts', 'old content', 'new content');
      expect(bridge.request).toHaveBeenCalledWith(MessageType.OPEN_DIFF, {
        filePath: '/path/file.ts',
        oldContent: 'old content',
        newContent: 'new content',
      });
    });
  });

  describe('resolveDiff()', () => {
    const params = {
      toolUseId: 'tool-1',
      controlRequestId: 'ctrl-1',
      sessionId: 'sess-1',
      acceptedRanges: [],
    };

    it('sends RESOLVE_DIFF with the answer', async () => {
      vi.mocked(bridge.request).mockResolvedValue({ status: 'ok', outcome: 'applied' });
      await api.resolveDiff(params);
      expect(bridge.request).toHaveBeenCalledWith(MessageType.RESOLVE_DIFF, params);
    });

    it('resolves when the backend acknowledges the answer with status ok', async () => {
      vi.mocked(bridge.request).mockResolvedValue({ status: 'ok', outcome: 'applied' });
      await expect(api.resolveDiff(params)).resolves.toBeUndefined();
    });

    it('resolves on an ACK that carries no status, as the older backends send', async () => {
      // `request` resolves undefined for an ACK without a payload; that was a
      // success before the backend could say otherwise.
      vi.mocked(bridge.request).mockResolvedValue(undefined);
      await expect(api.resolveDiff(params)).resolves.toBeUndefined();
    });

    it('rejects with AnswerNotDeliveredError when the ACK carries status error (X1)', async () => {
      // The backend could not hand the answer to the CLI. `request` resolves
      // such an ACK like any other, so without this the caller would close the
      // review as if Claude had been told.
      vi.mocked(bridge.request).mockResolvedValue({
        status: 'error',
        error: 'The Claude session is no longer running; the review was kept open.',
      });

      const failure = await api.resolveDiff(params).catch((error: unknown) => error);

      expect(failure).toBeInstanceOf(AnswerNotDeliveredError);
      expect((failure as Error).message).toBe('The Claude session is no longer running; the review was kept open.');
    });

    it('still rejects when the ACK says error without a reason', async () => {
      vi.mocked(bridge.request).mockResolvedValue({ status: 'error' });
      await expect(api.resolveDiff(params)).rejects.toBeInstanceOf(AnswerNotDeliveredError);
    });

    it('lets a rejected request reject as itself, not as a delivery failure', async () => {
      // A transport failure is a different story from "the backend said no", and
      // the caller words them differently.
      vi.mocked(bridge.request).mockRejectedValue(new Error('Bridge disconnected'));
      const failure = await api.resolveDiff(params).catch((error: unknown) => error);
      expect(failure).not.toBeInstanceOf(AnswerNotDeliveredError);
      expect((failure as Error).message).toBe('Bridge disconnected');
    });
  });

  describe('getPermissionType()', () => {
    it('should return FileWrite for Write', () => {
      expect(api.getPermissionType('Write')).toBe(PermissionType.FileWrite);
    });

    it('should return FileWrite for Edit', () => {
      expect(api.getPermissionType('Edit')).toBe(PermissionType.FileWrite);
    });

    it('should return FileDelete for Delete', () => {
      expect(api.getPermissionType('Delete')).toBe(PermissionType.FileDelete);
    });

    it('should return BashExecute for Bash', () => {
      expect(api.getPermissionType('Bash')).toBe(PermissionType.BashExecute);
    });

    it('should return null for Read', () => {
      expect(api.getPermissionType('Read')).toBeNull();
    });

    it('should return null for unknown tool', () => {
      expect(api.getPermissionType('SomeCustomTool')).toBeNull();
    });
  });

  describe('getRiskLevel()', () => {
    it('should return High for Bash', () => {
      expect(api.getRiskLevel('Bash')).toBe(RiskLevel.High);
    });

    it('should return High for Delete', () => {
      expect(api.getRiskLevel('Delete')).toBe(RiskLevel.High);
    });

    it('should return Medium for Write', () => {
      expect(api.getRiskLevel('Write')).toBe(RiskLevel.Medium);
    });

    it('should return Medium for Edit', () => {
      expect(api.getRiskLevel('Edit')).toBe(RiskLevel.Medium);
    });

    it('should return Low for Read', () => {
      expect(api.getRiskLevel('Read')).toBe(RiskLevel.Low);
    });

    it('should return Low for unknown tool', () => {
      expect(api.getRiskLevel('Unknown')).toBe(RiskLevel.Low);
    });
  });

  describe('requiresPermission()', () => {
    it('should return true for Write', () => {
      expect(api.requiresPermission('Write')).toBe(true);
    });

    it('should return true for Bash', () => {
      expect(api.requiresPermission('Bash')).toBe(true);
    });

    it('should return false for Read', () => {
      expect(api.requiresPermission('Read')).toBe(false);
    });
  });
});
