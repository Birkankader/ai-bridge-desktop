import { useEffect, useMemo, useRef } from 'react';
import { XMarkIcon } from '@heroicons/react/24/outline';
import { Portal } from '@/components/Portal';
import { useEscapeLayer } from '@/components/escapeLayer';
import { AgentTranscriptBody } from '@/components/AgentTranscriptModal/AgentTranscriptBody';
import { useTranslation } from '@/i18n';
import type { ChildSessionRow, WorkflowAgent } from '@/shared';

interface Props {
  row: ChildSessionRow;
  onClose: () => void;
}

/**
 * A subagent of an external agent, opened from the rail: it is not a chat this app can load, so the
 * transcript the CLI wrote (Claude Code) or the call its parent's history holds (ACP harness) is
 * shown read-only.
 */
export function ChildChatDialog({ row, onClose }: Props) {
  const { t } = useTranslation('shell');
  const { t: tc } = useTranslation('common');
  const closeRef = useRef<HTMLButtonElement>(null);
  useEscapeLayer(true);
  useEffect(() => {
    closeRef.current?.focus();
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape') onClose(); };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);
  // A newer time on the row reads the transcript again.
  const agent = useMemo<WorkflowAgent | undefined>(() => row.agentId ? {
    agentId: row.agentId, label: row.title, status: row.status === 'running' ? 'running' : 'done',
    tokens: 0, tools: 0, durationMs: row.updatedAt ? Date.parse(row.updatedAt) : 0,
  } : undefined, [row.agentId, row.title, row.status, row.updatedAt]);

  return (
    <Portal>
      <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4" onClick={onClose}>
        <div
          role="dialog"
          aria-modal="true"
          aria-label={row.title}
          data-child-chat-dialog
          onClick={(event) => event.stopPropagation()}
          className="flex h-[80vh] w-full max-w-3xl flex-col overflow-hidden rounded-lg border border-border-default bg-surface-raised shadow-token-md"
        >
          <header className="flex items-center gap-2 border-b border-border-default px-4 py-2">
            <h2 className="m-0 min-w-0 flex-1 truncate text-[1rem] font-semibold">{row.title}</h2>
            <button ref={closeRef} type="button" onClick={onClose} aria-label={tc('confirmDialog.cancel')} className="grid h-7 w-7 place-items-center rounded-md text-text-secondary hover:bg-surface-hover hover:text-text-primary">
              <XMarkIcon aria-hidden="true" className="h-4 w-4" />
            </button>
          </header>
          {row.kind === 'claude'
            ? <div className="flex min-h-0 flex-1 flex-col"><AgentTranscriptBody transcriptDir={row.transcriptDir} agent={agent} /></div>
            : (
              <div className="min-h-0 flex-1 space-y-3 overflow-auto p-4 text-sm">
                <section>
                  <h3 className="m-0 mb-1 text-xs font-medium text-text-secondary">{t('rail.childPrompt')}</h3>
                  <pre className="m-0 whitespace-pre-wrap break-words font-sans">{row.prompt}</pre>
                </section>
                <section>
                  <h3 className="m-0 mb-1 text-xs font-medium text-text-secondary">{t('rail.childResult')}</h3>
                  <pre className="m-0 whitespace-pre-wrap break-words font-sans">{row.result || t('rail.childNoResult')}</pre>
                </section>
              </div>
            )}
        </div>
      </div>
    </Portal>
  );
}
