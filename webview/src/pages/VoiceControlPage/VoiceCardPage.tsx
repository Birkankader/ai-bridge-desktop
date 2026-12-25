import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { CheckIcon, ClipboardDocumentIcon, XMarkIcon } from '@heroicons/react/20/solid';
import { ICON_BUTTON_CLASS } from '@/components/Button';
import { ReleaseNotes } from '@/components/WhatsNew/ReleaseNotes';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { useVoiceSettings } from './useVoiceSettings';
import './voiceControl.css';

const COPIED_MS = 1_600;

/**
 * The card of voice control (`/voice-card`): a small window beside the bar with an answer that is
 * read and not heard, such as a summary. It fills while the model writes it. What it says came from a
 * model that read the screen, so it is drawn without links, pictures or markup.
 */
export function VoiceCardPage() {
  const { t } = useTranslation('voice');
  const { send, isConnected } = useBridgeContext();
  const { data } = useVoiceSettings();
  const card = data?.state.session?.card ?? null;
  const [copied, setCopied] = useState(false);

  useLayoutEffect(() => {
    document.documentElement.classList.add('voice-control-window');
    return () => document.documentElement.classList.remove('voice-control-window');
  }, []);

  // The window is as high as the text, as far as the screen has room; the rest scrolls.
  const rootRef = useRef<HTMLElement>(null);
  const scrollerRef = useRef<HTMLDivElement>(null);
  const textRef = useRef<HTMLDivElement>(null);
  const id = card?.id;
  useEffect(() => {
    const [root, scroller, text] = [rootRef.current, scrollerRef.current, textRef.current];
    if (id === undefined || !root || !scroller || !text || !isConnected || typeof ResizeObserver === 'undefined') return undefined;
    let last = 0;
    const fit = () => {
      const height = Math.ceil(root.offsetHeight - scroller.offsetHeight + text.offsetHeight);
      if (height === last || text.offsetHeight === 0) return;
      last = height;
      void send(MessageType.RESIZE_VOICE_CARD, { height }).catch(() => undefined);
    };
    const observer = new ResizeObserver(fit);
    observer.observe(text);
    return () => observer.disconnect();
  }, [send, isConnected, id]);
  useLayoutEffect(() => { if (scrollerRef.current) scrollerRef.current.scrollTop = 0; }, [id]);

  useEffect(() => {
    if (!copied) return undefined;
    const timer = window.setTimeout(() => setCopied(false), COPIED_MS);
    return () => window.clearTimeout(timer);
  }, [copied]);
  const copy = useCallback(() => {
    send(MessageType.CONTROL_VOICE, { action: 'copy_card' }).then(() => setCopied(true), () => undefined);
  }, [send]);
  const close = useCallback(() => {
    void send(MessageType.CONTROL_VOICE, { action: 'close_card' }).catch(() => undefined);
  }, [send]);

  if (!card) return null;
  const copyLabel = t(copied ? 'card.copied' : 'card.copy');
  return (
    <main ref={rootRef} className="voice-card" data-skin={data?.config.skin ?? 'app'} aria-busy={card.writing} data-testid="voice-card">
      <div className="voice-card__sheet">
        <header className="voice-card__head" data-window-drag onPointerDown={event => {
          // The window has no title bar of its own; its head moves it.
          if (event.button !== 0 || (event.target as Element).closest('button')) return;
          void send(MessageType.WINDOW_START_DRAGGING, {}).catch(() => undefined);
        }}>
          <h1 title={card.title || undefined}>{card.title || t('card.untitled')}</h1>
          <button type="button" className={ICON_BUTTON_CLASS} aria-label={copyLabel} title={copyLabel} disabled={card.writing}
            onMouseDown={event => event.preventDefault()} onClick={copy}>
            {copied ? <CheckIcon className="h-4 w-4" aria-hidden="true" /> : <ClipboardDocumentIcon className="h-4 w-4" aria-hidden="true" />}
          </button>
          <button type="button" className={ICON_BUTTON_CLASS} aria-label={t('card.close')} title={t('card.close')}
            onMouseDown={event => event.preventDefault()} onClick={close}>
            <XMarkIcon className="h-4 w-4" aria-hidden="true" />
          </button>
        </header>
        <div ref={scrollerRef} className="voice-card__body">
          <div ref={textRef} className="voice-card__text">
            <ReleaseNotes notes={card.text} className="text-body" />
            {card.writing && <span className="voice-card__writing" role="status" aria-label={t('card.writing')} />}
          </div>
        </div>
      </div>
    </main>
  );
}
