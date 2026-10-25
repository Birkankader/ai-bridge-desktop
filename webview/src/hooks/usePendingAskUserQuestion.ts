import { useMemo, useState, useCallback, useEffect } from 'react';
import { LoadedMessageDto } from '@/types';
import { LoadedMessageType, ToolUseBlockDto } from '@/dto';
import { getBridgeClient } from '@/api/bridge/BridgeClient';
import type { CliControlRequestEvent } from '@/types';
import { MessageType } from '@/shared';

interface AskUserQuestionOption {
  label: string;
  description: string;
}

interface AskUserQuestionItem {
  question: string;
  header: string;
  options: Array<AskUserQuestionOption>;
  multiSelect: boolean;
}

export interface PendingAskUserQuestion {
  toolUse: ToolUseBlockDto & {
    input: {
      questions: Array<AskUserQuestionItem>;
    };
  };
  message: LoadedMessageDto;
  controlRequestId?: string;
}

/**
 * A transcript content block as the scan below reads it. Only the fields it
 * checks are named; a tool_use block that passes the checks is a full
 * AskUserQuestion call.
 */
interface ScannedBlock {
  type?: string;
  id: string;
  tool_use_id?: string;
  name?: string;
  input?: { questions?: Array<{ question?: unknown }> };
}

export function usePendingAskUserQuestion(
  messages: LoadedMessageDto[],
  isStreaming: boolean
): {
  pending: PendingAskUserQuestion | null;
  dismiss: (toolUseId: string) => void;
  /** Bring a dismissed question back (its answer never reached the backend), with the control request it was waiting on. */
  restore: (toolUseId: string, controlRequestId?: string) => void;
} {
  const [dismissedIds, setDismissedIds] = useState<Set<string>>(new Set());

  // Maps tool_use_id to the control_request's request_id (kept in state so useMemo is guaranteed to re-run)
  const [controlRequestIds, setControlRequestIds] = useState<Map<string, string>>(new Map());

  // Subscribe to control_request events from CLI_EVENT
  useEffect(() => {
    const bridge = getBridgeClient();
    const unsubscribe = bridge.subscribe(MessageType.CLI_EVENT, (message) => {
      const cliEvent = message.payload as CliControlRequestEvent | undefined;
      if (cliEvent?.type !== 'control_request') return;

      const request = cliEvent?.request;
      if (request?.subtype === 'can_use_tool' && request?.tool_name === 'AskUserQuestion') {
        const toolUseId = request.tool_use_id as string;
        const requestId = cliEvent.request_id as string;
        if (toolUseId && requestId) {
          setControlRequestIds(prev => new Map(prev).set(toolUseId, requestId));
        }
      }
    });
    return unsubscribe;
  }, []);

  const pending = useMemo(() => {
    // Collect all tool_result IDs (these are answered)
    const answeredToolIds = new Set<string>();
    for (const msg of messages) {
      if (msg.type === LoadedMessageType.User && Array.isArray(msg.message?.content)) {
        for (const block of msg.message.content as unknown as ScannedBlock[]) {
          if (block.type === 'tool_result' && block.tool_use_id) {
            answeredToolIds.add(block.tool_use_id);
          }
        }
      }
    }

    // Find the last AskUserQuestion tool_use
    for (let i = messages.length - 1; i >= 0; i--) {
      const msg = messages[i];
      if (
        msg.type === LoadedMessageType.Assistant &&
        Array.isArray(msg.message?.content)
      ) {
        for (const block of msg.message.content as unknown as ScannedBlock[]) {
          if (
            block.type === 'tool_use' &&
            block.name === 'AskUserQuestion' &&
            !answeredToolIds.has(block.id) &&
            !dismissedIds.has(block.id) &&
            // Validate questions are fully formed
            Array.isArray(block.input?.questions) &&
            block.input.questions.length > 0 &&
            typeof block.input.questions[0].question === 'string'
          ) {
            const controlRequestId = controlRequestIds.get(block.id);
            // If the control_request has arrived, show the panel regardless of streaming state
            // Without a control_request, show it only after streaming finishes (fallback)
            if (controlRequestId || (!isStreaming && !msg.isStreaming)) {
              return {
                toolUse: block as unknown as PendingAskUserQuestion['toolUse'],
                message: msg,
                controlRequestId,
              };
            }
          }
        }
      }
    }

    return null;
  }, [messages, isStreaming, dismissedIds, controlRequestIds]);

  const dismiss = useCallback((toolUseId: string) => {
    setDismissedIds(prev => new Set(prev).add(toolUseId));
    setControlRequestIds(prev => {
      const next = new Map(prev);
      next.delete(toolUseId);
      return next;
    });
  }, []);

  const restore = useCallback((toolUseId: string, controlRequestId?: string) => {
    setDismissedIds(prev => {
      if (!prev.has(toolUseId)) return prev;
      const next = new Set(prev);
      next.delete(toolUseId);
      return next;
    });
    // dismiss() forgot the control request; the restored panel must answer the same one.
    if (controlRequestId) {
      setControlRequestIds(prev => new Map(prev).set(toolUseId, controlRequestId));
    }
  }, []);

  return { pending, dismiss, restore };
}
