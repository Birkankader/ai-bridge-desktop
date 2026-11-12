import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import { ArrowPathIcon, CursorArrowRaysIcon, GlobeAltIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { insertIntoComposer } from '../ChatInput/composerEvents';
import { PanelChrome } from './PanelChrome';
import { readPanelHeight, setPanelOpen, usePanelOpen } from './panelState';
import { formatPreviewPick, type PreviewPick } from './previewPick';
import { usePreviewPlacement } from './previewPlacement';

const DEFAULT_ADDRESS = 'http://localhost:3000';

interface PreviewState {
  open?: boolean;
  picking?: boolean;
  url?: string;
}

interface Answer extends PreviewState {
  status?: string;
  error?: string;
  ports?: number[];
}

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';
const addressBarClass = 'flex items-center gap-2 rounded-[10px] border border-border-subtle bg-surface-raised py-1 pe-1 ps-2.5 shadow-token-sm transition-colors focus-within:border-border-focus';
const primaryClass = `inline-flex h-[28px] shrink-0 items-center justify-center rounded-[8px] bg-accent-primary px-3 text-[0.923rem] font-medium text-accent-primary-fg transition-colors hover:bg-accent-primary-hover ${FOCUS} focus-visible:outline-offset-1`;
const iconClass = `inline-flex h-[28px] w-[28px] shrink-0 items-center justify-center rounded-[8px] text-text-secondary transition-colors hover:bg-surface-hover hover:text-text-primary ${FOCUS} disabled:opacity-45 disabled:hover:bg-transparent disabled:hover:text-text-secondary`;
const chipClass =`inline-flex h-[24px] items-center justify-center rounded-full bg-surface-sunken px-2.5 font-mono text-[0.8461rem] text-text-primary transition-colors hover:bg-surface-hover ${FOCUS}`;

/**
 * The browser preview: its bar, and the box the page is shown in. The page is a web view of its own
 * that the window lays over that box, and it has no way to talk to the app: what a pick brings is
 * the page's text, and it lands in the composer for the user to read and send, or not.
 */
export function PreviewPanel() {
  const { t } = useTranslation('chat');
  const { send, subscribe } = useBridgeContext();
  const open = usePanelOpen('preview');
  const sessionId = useSessionContextOrNull()?.currentSessionId ?? null;
  const [height, setHeight] = useState(() => readPanelHeight('preview'));
  const [address, setAddress] = useState(DEFAULT_ADDRESS);
  const [ports, setPorts] = useState<number[]>([]);
  const [state, setState] = useState<PreviewState>({});
  const [error, setError] = useState<string | null>(null);
  const viewport = useRef<HTMLDivElement>(null);
  // The page follows this box for as long as the panel is on screen, and is hidden with it.
  usePreviewPlacement(viewport, open, send);

  useEffect(() => {
    const stopState = subscribe(MessageType.PREVIEW_STATE, (message) => {
      setState((message.payload ?? {}) as PreviewState);
    });
    const stopPick = subscribe(MessageType.PREVIEW_ELEMENT_PICKED, (message) => {
      insertIntoComposer(formatPreviewPick((message.payload ?? {}) as PreviewPick));
    });
    return () => {
      stopState();
      stopPick();
    };
  }, [subscribe]);

  useEffect(() => {
    if (!open) return;
    let current = true;
    send<Answer>(MessageType.GET_PREVIEW_STATE, sessionId ? { sessionId } : {})
      .then((answer) => {
        if (!current || answer?.status !== 'ok') return;
        setState(answer);
        setPorts(answer.ports ?? []);
      })
      .catch(() => {
        // The panel still works without the ports it could have offered.
      });
    return () => {
      current = false;
    };
  }, [open, send, sessionId]);

  const act = useCallback(
    async (type: MessageType, payload: Record<string, unknown>) => {
      setError(null);
      try {
        const answer = await send<Answer>(type, payload);
        if (answer?.status === 'ok') return answer;
        setError(answer?.error || t('preview.failed'));
      } catch (caught) {
        setError(caught instanceof Error ? caught.message : String(caught));
      }
      return null;
    },
    [send, t],
  );

  const show = useCallback(
    (url: string) => {
      void act(MessageType.OPEN_PREVIEW, { url }).then((answer) => {
        if (answer?.url) setAddress(answer.url);
      });
    },
    [act],
  );

  const submit = (event: FormEvent) => {
    event.preventDefault();
    show(address);
  };

  // Hidden as a whole while closed, frame included, like the other panels: it stays mounted so the
  // address typed and the state the core pushed are still there when it opens again.
  return (
    <div className={open ? 'contents' : 'hidden'}>
      <PanelChrome
        id="preview"
        title={t('preview.title')}
        height={height}
        onHeight={setHeight}
        onClose={() => setPanelOpen('preview', false)}
      >
        <div className="flex h-full min-w-0 flex-1 flex-col text-[0.923rem]">
          {/* The browser's own bar: the address with its action, then reload, pick and close. */}
          <div className="flex shrink-0 flex-col gap-2 border-b border-border-subtle p-2">
            <div className="flex items-center gap-1">
              <form className={`${addressBarClass} min-w-0 flex-1`} onSubmit={submit}>
                <GlobeAltIcon className="h-4 w-4 shrink-0 text-text-tertiary" aria-hidden="true" />
                <input
                  className="min-w-0 flex-1 bg-transparent py-1 text-text-primary outline-none placeholder:text-text-tertiary"
                  value={address}
                  onChange={(event) => setAddress(event.target.value)}
                  spellCheck={false}
                  aria-label={t('preview.address')}
                  placeholder={DEFAULT_ADDRESS}
                />
                <button type="submit" className={primaryClass}>{t('preview.open')}</button>
              </form>
              <button
                type="button"
                className={iconClass}
                disabled={!state.open || !state.url}
                title={t('preview.reload')}
                aria-label={t('preview.reload')}
                onClick={() => { if (state.url) show(state.url); }}
              >
                <ArrowPathIcon className="h-4 w-4" aria-hidden="true" />
              </button>
              <button
                type="button"
                className={`${iconClass} ${state.picking ? 'bg-accent-primary-subtle text-accent-primary-hover hover:bg-accent-primary-subtle' : ''}`}
                disabled={!state.open}
                aria-pressed={!!state.picking}
                title={state.picking ? t('preview.stopPicking') : t('preview.pick')}
                aria-label={state.picking ? t('preview.stopPicking') : t('preview.pick')}
                onClick={() => void act(MessageType.SET_PREVIEW_PICKING, { on: !state.picking })}
              >
                <CursorArrowRaysIcon className="h-4 w-4" aria-hidden="true" />
              </button>
              <button
                type="button"
                className={iconClass}
                disabled={!state.open}
                title={t('preview.close')}
                aria-label={t('preview.close')}
                onClick={() => void act(MessageType.CLOSE_PREVIEW, {})}
              >
                <XMarkIcon className="h-4 w-4" aria-hidden="true" />
              </button>
            </div>
            {ports.length > 0 && (
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="me-0.5 text-[0.8461rem] text-text-tertiary">{t('preview.seenPorts')}</span>
                {ports.map((port) => (
                  <button key={port} type="button" className={chipClass} onClick={() => show(String(port))}>
                    {port}
                  </button>
                ))}
              </div>
            )}
            {error && <p role="alert" className="rounded-[8px] bg-state-error-bg px-2.5 py-1.5 text-state-error-fg">{error}</p>}
            {state.open && state.picking && (
              <p role="status" className="flex items-center gap-2 rounded-[8px] bg-accent-primary-subtle px-2.5 py-1.5 text-text-primary">
                <span aria-hidden="true" className="h-1.5 w-1.5 shrink-0 animate-pulse rounded-full bg-accent-primary" />
                {t('preview.pickingHint')}
              </p>
            )}
          </div>
          {/* The page: a web view of its own, laid over this box by the window (previewPlacement).
              What is drawn here shows only while there is no page, or while the page steps aside
              for a dialog or a menu. */}
          <div ref={viewport} data-preview-viewport className="relative flex min-h-[96px] min-w-0 flex-1 flex-col items-center justify-center bg-surface-sunken">
            {state.open ? (
              <p role="status" className="max-w-full break-all px-4 text-center text-text-tertiary">
                {t('preview.showing', { url: state.url ?? '' })}
              </p>
            ) : (
              <div className="flex flex-col items-center gap-2.5 px-4 py-5 text-center">
                <span aria-hidden="true" className="grid h-9 w-9 place-items-center rounded-full bg-accent-primary-subtle text-accent-primary-hover">
                  <GlobeAltIcon className="h-5 w-5" />
                </span>
                <p role="status" className="max-w-[38ch] text-text-secondary">{t('preview.hint')}</p>
              </div>
            )}
          </div>
        </div>
      </PanelChrome>
    </div>
  );
}
