import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { insertIntoComposer } from '../ChatInput/composerEvents';
import { PanelChrome } from './PanelChrome';
import { readPanelHeight, setPanelOpen, usePanelOpen } from './panelState';
import { formatPreviewPick, type PreviewPick } from './previewPick';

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

const buttonClass = 'inline-flex h-[26px] items-center justify-center rounded-md border border-border-default px-2 text-[0.8461rem] text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus disabled:opacity-50 disabled:hover:bg-transparent';
const fieldClass = 'min-w-0 flex-1 rounded-md border border-border-default bg-surface-raised px-2 py-1 text-[0.923rem] text-text-primary outline-none focus:border-border-focus';

/**
 * The browser preview's controls. The page itself is in a window of its own, which has no way to
 * talk to the app: what a pick brings is the page's text, and it lands in the composer for the user
 * to read and send, or not.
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
        <div className="flex h-full flex-col gap-2 overflow-auto p-2 text-[0.923rem]">
          <form className="flex items-center gap-2" onSubmit={submit}>
            <input
              className={fieldClass}
              value={address}
              onChange={(event) => setAddress(event.target.value)}
              spellCheck={false}
              aria-label={t('preview.address')}
              placeholder={DEFAULT_ADDRESS}
            />
            <button type="submit" className={buttonClass}>{t('preview.open')}</button>
            <button
              type="button"
              className={buttonClass}
              disabled={!state.open}
              aria-pressed={!!state.picking}
              onClick={() => void act(MessageType.SET_PREVIEW_PICKING, { on: !state.picking })}
            >
              {state.picking ? t('preview.stopPicking') : t('preview.pick')}
            </button>
            <button
              type="button"
              className={buttonClass}
              disabled={!state.open}
              onClick={() => void act(MessageType.CLOSE_PREVIEW, {})}
            >
              {t('preview.close')}
            </button>
          </form>
          {ports.length > 0 && (
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-text-secondary">{t('preview.seenPorts')}</span>
              {ports.map((port) => (
                <button key={port} type="button" className={buttonClass} onClick={() => show(String(port))}>
                  {port}
                </button>
              ))}
            </div>
          )}
          {error && <p role="alert" className="text-state-error-fg">{error}</p>}
          <p role="status" className="break-all text-text-secondary">
            {state.picking
              ? t('preview.pickingHint')
              : state.open
                ? t('preview.showing', { url: state.url ?? '' })
                : t('preview.hint')}
          </p>
        </div>
      </PanelChrome>
    </div>
  );
}
