import { useCallback, useEffect, useRef } from 'react';
import toast from 'react-hot-toast';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { LoadedMessageType } from '@/dto/common';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import type { LoadedMessageDto } from '@/types';
import { parseUserContent } from './message-renderers/utils/parseUserContent';

export interface ExportLabels {
  user: string;
  assistant: string;
  tool: (name: string) => string;
  result: string;
}

/** A fence the text's own backticks cannot close. */
function fenced(text: string, language = ''): string {
  const longest = Math.max(2, ...(text.match(/`+/g) ?? []).map(run => run.length));
  const fence = '`'.repeat(longest + 1);
  return `${fence}${language}\n${text}\n${fence}`;
}

function resultText(content: unknown): string {
  if (typeof content === 'string') return content;
  if (Array.isArray(content)) {
    return content
      .map(part => (part && typeof part === 'object' && typeof (part as { text?: unknown }).text === 'string'
        ? (part as { text: string }).text
        : ''))
      .filter(Boolean)
      .join('\n');
  }
  return '';
}

interface Part {
  /** What a person or the model wrote, as opposed to what tools did. */
  said: boolean;
  markdown: string;
}

function partsOf(message: LoadedMessageDto, isUser: boolean, labels: ExportLabels): Part[] {
  const content = message.message?.content;
  const prose = (text: string): Part[] => {
    const clean = (isUser ? parseUserContent(text).text : text).trim();
    return clean ? [{ said: true, markdown: clean }] : [];
  };
  if (typeof content === 'string') return prose(content);
  if (!Array.isArray(content)) return [];
  return (content as unknown as Array<Record<string, unknown>>).flatMap((block): Part[] => {
    if (block.type === 'text' && typeof block.text === 'string') return prose(block.text);
    if (block.type === 'tool_use') {
      const input = JSON.stringify(block.input ?? {}, null, 2);
      return [{ said: false, markdown: `**${labels.tool(String(block.name ?? ''))}**\n\n${fenced(input, 'json')}` }];
    }
    if (block.type === 'tool_result') {
      const text = resultText(block.content).trim();
      return text ? [{ said: false, markdown: `**${labels.result}**\n\n${fenced(text, 'text')}` }] : [];
    }
    // Thinking and image bytes are left out: this is the conversation, for reading.
    return [];
  });
}

/**
 * The chat as a Markdown document. It is written here because the messages of every
 * agent are only assembled into one shape in this layer: a built-in chat's journal
 * is projected into them on the way to the screen.
 */
export function chatToMarkdown(title: string, messages: readonly LoadedMessageDto[], labels: ExportLabels): string {
  const sections: string[] = title ? [`# ${title}`] : [];
  let speaker: 'user' | 'assistant' | null = null;
  for (const message of messages) {
    const isUser = message.type === LoadedMessageType.User;
    if (!isUser && message.type !== LoadedMessageType.Assistant) continue;
    const parts = partsOf(message, isUser, labels);
    if (parts.length === 0) continue;
    // A tool's result arrives as a user entry, but nobody said it: it stays in the agent's turn.
    const next = isUser && parts.some(part => part.said) ? 'user' : 'assistant';
    if (next !== speaker) {
      sections.push(`## ${next === 'user' ? labels.user : labels.assistant}`);
      speaker = next;
    }
    sections.push(...parts.map(part => part.markdown));
  }
  return `${sections.join('\n\n')}\n`;
}

/** A title as a file name on every OS. */
export function exportFileName(title: string): string {
  // eslint-disable-next-line no-control-regex
  const safe = title.replace(/[<>:"/\\|?*\u0000-\u001f]+/g, ' ').replace(/\s+/g, ' ').replace(/^[\s.]+|[\s.]+$/g, '').slice(0, 100);
  return `${safe || 'chat'}.md`;
}

const EXPORT_CHAT_EVENT = 'export-chat';

/** The button lives in the top bar; the messages live with the chat page. */
export function requestChatExport(): void {
  window.dispatchEvent(new Event(EXPORT_CHAT_EVENT));
}

/** How long a page of older messages gets to arrive before the export stops waiting for it. */
const PAGE_WAIT_POLL_MS = 20;
const PAGE_WAIT_POLLS = 100;

interface ExportParams {
  sessionId: string | null;
  title: string;
  messages: readonly LoadedMessageDto[];
  hasMoreOlder: boolean;
  oldestLoadedUuid: string | null;
  loadOlder: (sessionId: string, beforeUuid: string) => Promise<void>;
}

interface ExportAnswer {
  status?: 'saved' | 'cancelled' | 'error';
  error?: string;
}

/**
 * Handles the export request for the chat on screen. A long chat is paged, so its older
 * pages are loaded first (as "Load older messages" would): the export is the whole chat.
 */
export function useExportChat(params: ExportParams): void {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const latest = useRef(params);
  latest.current = params;
  const exporting = useRef(false);

  const loadEverything = useCallback(async () => {
    const sessionId = latest.current.sessionId;
    while (latest.current.sessionId === sessionId && latest.current.hasMoreOlder && latest.current.oldestLoadedUuid && sessionId) {
      const cursor = latest.current.oldestLoadedUuid;
      await latest.current.loadOlder(sessionId, cursor);
      // The page reaches the state a moment after the request's answer.
      for (let poll = 0; poll < PAGE_WAIT_POLLS && latest.current.oldestLoadedUuid === cursor && latest.current.hasMoreOlder; poll++) {
        await new Promise(resolve => setTimeout(resolve, PAGE_WAIT_POLL_MS));
      }
      if (latest.current.oldestLoadedUuid === cursor) throw new Error('an older page did not arrive');
    }
  }, []);

  const run = useCallback(async () => {
    const { sessionId } = latest.current;
    if (!sessionId || exporting.current) return;
    exporting.current = true;
    try {
      await loadEverything();
      if (latest.current.sessionId !== sessionId) return;
      const { title, messages } = latest.current;
      const text = chatToMarkdown(title, messages, {
        user: t('exportChat.user'),
        assistant: t('exportChat.assistant'),
        tool: name => t('exportChat.tool', { name }),
        result: t('exportChat.result'),
      });
      const answer = await send<ExportAnswer>(
        MessageType.EXPORT_CHAT,
        { fileName: exportFileName(title), text },
        { timeout: DIALOG_REQUEST_TIMEOUT_MS },
      );
      if (answer?.status === 'saved') toast.success(t('exportChat.saved'));
      else if (answer?.status !== 'cancelled') throw new Error(answer?.error ?? 'no answer');
    } catch (error) {
      console.error('[useExportChat] Failed to export the chat:', error);
      toast.error(t('exportChat.failed', { error: error instanceof Error ? error.message : String(error) }));
    } finally {
      exporting.current = false;
    }
  }, [loadEverything, send, t]);

  useEffect(() => {
    const onRequest = () => void run();
    window.addEventListener(EXPORT_CHAT_EVENT, onRequest);
    return () => window.removeEventListener(EXPORT_CHAT_EVENT, onRequest);
  }, [run]);
}
