import { CodeBracketIcon, DocumentTextIcon, GlobeAltIcon } from '@heroicons/react/24/outline';
import { ArrowTopRightOnSquareIcon } from '@heroicons/react/20/solid';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { Button } from '@/components/Button';
import type { CanvasKind } from '@/shared';
import type { CanvasCardFacts } from './canvasCard';
import { openCanvasDocument, openCanvasInBrowser } from '../panels/canvasStore';

const KIND_ICON: Record<CanvasKind, typeof DocumentTextIcon> = {
  markdown: DocumentTextIcon,
  code: CodeBracketIcon,
  html: GlobeAltIcon,
};

/**
 * What the agent wrote on the canvas, as a card in the conversation: the document's name, its kind
 * and version, and the way to it. A click opens the Canvas tab on that document; an HTML page also
 * opens in the user's browser, where its scripts run.
 */
export function CanvasDocumentCard({ facts }: { facts: CanvasCardFacts }) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const session = useSessionContextOrNull();
  const sessionId = session?.currentSessionId ?? null;
  const workingDir = session?.workingDirectory ?? null;
  const Icon = KIND_ICON[facts.kind];
  const title = facts.title || t('canvas.untitled');
  const open = () => {
    if (sessionId) openCanvasDocument(sessionId, facts.id);
  };
  return (
    <div
      data-canvas-card={facts.id}
      className="my-1.5 flex max-w-[560px] items-center gap-3 rounded-[10px] border border-border-default bg-surface-raised px-3 py-2.5 shadow-token-sm"
    >
      <button
        type="button"
        onClick={open}
        disabled={!sessionId}
        className="flex min-w-0 flex-1 items-center gap-3 rounded-[8px] text-start focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
        aria-label={t('canvas.openNamed', { title })}
      >
        <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[8px] bg-surface-sunken text-text-secondary">
          <Icon aria-hidden="true" className="h-5 w-5" />
        </span>
        <span className="min-w-0">
          <span className="block truncate text-body font-medium text-text-primary">{title}</span>
          <span className="block truncate text-caption text-text-tertiary">
            {t('canvas.cardMeta', { kind: t(`canvas.kind.${facts.kind}`), version: facts.version })}
          </span>
        </span>
      </button>
      {facts.kind === 'html' && sessionId && workingDir && (
        <Button
          size="sm"
          variant="line"
          onClick={() => { void openCanvasInBrowser(send, { workingDir, sessionId, id: facts.id }); }}
        >
          <ArrowTopRightOnSquareIcon aria-hidden="true" className="me-1 h-3.5 w-3.5" />
          {t('canvas.openInBrowser')}
        </Button>
      )}
      <Button size="sm" variant={facts.kind === 'html' ? 'quiet' : 'line'} onClick={open} disabled={!sessionId}>
        {t('canvas.open')}
      </Button>
    </div>
  );
}
