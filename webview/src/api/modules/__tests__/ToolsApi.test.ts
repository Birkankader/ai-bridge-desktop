import { describe, it, expect, vi, beforeEach } from 'vitest';
import { ToolsApi, AnswerNotDeliveredError } from '../ToolsApi';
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

  describe('resolveDiff()', () => {
    const params = {
      toolUseId: 'tool-1',
      controlRequestId: 'ctrl-1',
      sessionId: 'sess-1',
      acceptedRanges: [],
    };

    it('sends RESOLVE_DIFF with the answer', async () => {
      vi.mocked(bridge.request).mockResolvedValue({ status: 'ok', outcome: 'answered' });
      await api.resolveDiff(params);
      expect(bridge.request).toHaveBeenCalledWith(MessageType.RESOLVE_DIFF, params);
    });

    it('resolves answered when the backend acknowledges the answer with status ok', async () => {
      vi.mocked(bridge.request).mockResolvedValue({ status: 'ok', outcome: 'answered' });
      await expect(api.resolveDiff(params)).resolves.toEqual({ outcome: 'answered' });
    });

    it('resolves on an ACK that carries no status, as the older backends send', async () => {
      // `request` resolves undefined for an ACK without a payload; that was a
      // success before the backend could say otherwise.
      vi.mocked(bridge.request).mockResolvedValue(undefined);
      await expect(api.resolveDiff(params)).resolves.toEqual({ outcome: 'answered' });
    });

    it('resolves held when the backend kept the request open because the file moved', async () => {
      // An acknowledged request that is NOT a settled one: reading it as
      // answered is what closed the review with its question still open.
      vi.mocked(bridge.request).mockResolvedValue({ status: 'ok', outcome: 'held' });
      await expect(api.resolveDiff(params)).resolves.toEqual({ outcome: 'held' });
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
});
