import { useCallback, useEffect, useState } from 'react';
import type { TFunction } from 'i18next';
import { useBridge } from '@/hooks/useBridge';
import { useSessionContext } from '@/contexts/SessionContext';
import { MessageType } from '@/shared';
import { useTranslation } from '@/i18n';

/** What one built-in chat remembers as allowed. Held in memory by the core; command keys are only counted. */
interface ChatGrants {
  edits: boolean;
  commands: number;
  git: number;
  webHosts: string[];
  webSearches: number;
  mcp: number;
  rules: string[];
}

const EMPTY: ChatGrants = { edits: false, commands: 0, git: 0, webHosts: [], webSearches: 0, mcp: 0, rules: [] };

/** The list of what is remembered, one short phrase each; the row's tooltip carries it whole. */
function describe(grants: ChatGrants, t: TFunction): string[] {
  const parts: string[] = [];
  if (grants.edits) parts.push(t('native.chatGrants.edits'));
  if (grants.commands > 0) parts.push(t('native.chatGrants.commands', { count: grants.commands }));
  if (grants.git > 0) parts.push(t('native.chatGrants.git', { count: grants.git }));
  if (grants.webHosts.length > 0) parts.push(grants.webHosts.join(', '));
  if (grants.webSearches > 0) parts.push(t('native.chatGrants.webSearches', { count: grants.webSearches }));
  if (grants.mcp > 0) parts.push(t('native.chatGrants.mcp', { count: grants.mcp }));
  if (grants.rules.length > 0) parts.push(t('native.chatGrants.rules', { prefixes: grants.rules.join(', ') }));
  return parts;
}

/**
 * The footer of the permission-mode picker of a built-in chat: how many approvals the chat
 * remembers ("for this chat"), and Forget, after which the next call asks again. Nothing is shown
 * while nothing is remembered. The history of the chat is never touched.
 */
export function ChatGrantsRow() {
  const { t } = useTranslation('chat');
  const { send, isConnected } = useBridge();
  const sessionId = useSessionContext().currentSessionId || null;
  const [grants, setGrants] = useState<ChatGrants>(EMPTY);
  const [forgotten, setForgotten] = useState(false);
  const [error, setError] = useState('');

  const load = useCallback(async () => {
    if (!sessionId) return;
    try {
      const response = await send<Partial<ChatGrants> & { status?: string; error?: string }>(
        MessageType.GET_NATIVE_CHAT_GRANTS, { sessionId },
      );
      if (response?.status === 'error') throw new Error(response.error);
      setGrants({
        edits: response.edits === true,
        commands: Number(response.commands) || 0,
        git: Number(response.git) || 0,
        webHosts: Array.isArray(response.webHosts) ? response.webHosts : [],
        webSearches: Number(response.webSearches) || 0,
        mcp: Number(response.mcp) || 0,
        rules: Array.isArray(response.rules) ? response.rules : [],
      });
    } catch {
      // The picker works without this row; a failed read just leaves it out.
      setGrants(EMPTY);
    }
  }, [send, sessionId]);

  useEffect(() => {
    setForgotten(false);
    if (isConnected) void load();
  }, [load, isConnected]);

  const forget = async () => {
    if (!sessionId) return;
    setError('');
    try {
      const response = await send<{ status?: string; error?: string }>(MessageType.CLEAR_NATIVE_CHAT_GRANTS, { sessionId });
      if (response?.status === 'error') throw new Error(response.error);
      setGrants(EMPTY);
      setForgotten(true);
    } catch (caught) {
      setError(caught instanceof Error && caught.message ? caught.message : String(caught));
    }
  };

  const parts = describe(grants, t);
  const count = (grants.edits ? 1 : 0) + grants.commands + grants.git + grants.webHosts.length
    + grants.webSearches + grants.mcp + grants.rules.length;
  if (!sessionId || (count === 0 && !forgotten && !error)) return null;

  return (
    <>
      <div className="mx-1 my-1 border-t border-border-subtle" />
      <div className="mx-1 flex flex-wrap items-center gap-x-2.5 gap-y-1 rounded-md px-2.5 py-1.5" data-testid="chat-grants-row">
        {forgotten && count === 0
          ? <span role="status" className="min-w-0 flex-1 text-[0.8rem] text-text-tertiary">{t('native.chatGrants.forgotten')}</span>
          : <>
            <span className="min-w-0 flex-1 text-[0.8rem] text-text-secondary" title={parts.join(' · ')}>
              {t('native.chatGrants.summary', { count })}
            </span>
            <button
              type="button"
              onClick={() => { void forget(); }}
              className="rounded border border-border-default px-2 py-0.5 text-[0.8rem] text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
            >
              {t('native.chatGrants.forget')}
            </button>
          </>}
        {/* The tooltip is not reachable by touch or on a paired device, so the same list is text too. */}
        {parts.length > 0 && !(forgotten && count === 0) && <p className="m-0 basis-full break-words text-[0.75rem] text-text-tertiary" data-testid="chat-grants-detail">{parts.join(' · ')}</p>}
        {error && <span role="alert" className="text-[0.8rem] text-state-error-fg">{error}</span>}
      </div>
    </>
  );
}
