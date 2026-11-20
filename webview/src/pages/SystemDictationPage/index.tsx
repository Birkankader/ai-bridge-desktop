import { useCallback, useEffect, useRef, useState } from 'react';
import { MicrophoneIcon, XMarkIcon } from '@heroicons/react/20/solid';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { useDictation } from '../ChatPage/ChatInput/dictation/useDictation';

/** How long a problem stays on screen before the window closes by itself. */
const PROBLEM_MS = 6000;

/**
 * The dictation window (`/dictation`): opened by the Ctrl+Alt+Space shortcut at the foot of the
 * screen, without taking the focus. It listens at once, and the words of each phrase are typed into
 * the program that has the focus (`TYPE_DICTATED_TEXT`). The shortcut again (`STOP_SYSTEM_DICTATION`)
 * or the X stops listening; the window closes once the last words are typed. The model is the active
 * profile's speech-to-text model.
 */
export function SystemDictationPage() {
  const { t } = useTranslation('chat');
  const { send, subscribe, isConnected } = useBridgeContext();
  const [problem, setProblem] = useState('');
  const typedRef = useRef(false);
  const startedRef = useRef(false);
  const closingRef = useRef(false);
  const listenedRef = useRef(false);

  const close = useCallback(() => {
    void send(MessageType.WINDOW_CLOSE).catch(() => undefined);
  }, [send]);

  const type = useCallback((text: string) => {
    // A space between phrases, as the composer puts one; the first goes in as it is.
    const words = typedRef.current && !/^[\s.,;:!?)\]}]/.test(text) ? ` ${text}` : text;
    typedRef.current = true;
    send(MessageType.TYPE_DICTATED_TEXT, { text: words }).catch((failure: unknown) => {
      setProblem(failure instanceof Error ? failure.message : String(failure));
    });
  }, [send]);

  const dictation = useDictation(type);
  const { available, state, error, start, stop, level } = dictation;

  // Listen as soon as the window knows which model to use.
  useEffect(() => {
    if (!startedRef.current && available) {
      startedRef.current = true;
      void start();
    }
  }, [available, start]);

  // No model anywhere: say so, and go.
  const [checked, setChecked] = useState(false);
  useEffect(() => {
    if (!isConnected) return;
    const timer = window.setTimeout(() => setChecked(true), 3000);
    return () => window.clearTimeout(timer);
  }, [isConnected]);
  const missingModel = checked && !available && !startedRef.current;

  useEffect(() => subscribe(MessageType.STOP_SYSTEM_DICTATION, () => {
    closingRef.current = true;
    stop();
  }), [subscribe, stop]);

  const shown = problem || (error === 'denied' ? t('chatInput.dictation.denied')
    : error === 'no-microphone' ? t('chatInput.dictation.noMicrophone') : error)
    || (missingModel ? t('systemDictation.noModel') : '');

  // Done: listening stopped and every phrase typed. A problem stays readable for a while first.
  useEffect(() => {
    if (shown) {
      const timer = window.setTimeout(close, PROBLEM_MS);
      return () => window.clearTimeout(timer);
    }
    if (state === 'listening') listenedRef.current = true;
    else if (state === 'idle' && (listenedRef.current || closingRef.current)) close();
    return undefined;
  }, [shown, state, close]);

  const bars = [0.55, 1, 0.75, 0.9, 0.6].map(weight => Math.max(0.15, Math.min(1, level * weight * 1.6)));
  const status = shown
    || (state === 'listening' ? t('systemDictation.listening')
      : state === 'transcribing' ? t('chatInput.dictation.transcribing') : t('systemDictation.starting'));

  return (
    <div className="flex h-screen w-screen select-none items-center gap-3 overflow-hidden rounded-xl border border-border-default bg-surface-overlay px-4 text-text-primary">
      <MicrophoneIcon className={`h-5 w-5 shrink-0 ${state === 'listening' ? 'text-state-error-fg' : 'text-text-secondary'}`} aria-hidden="true" />
      {state === 'listening' && !shown && (
        <span className="flex h-5 items-end gap-[3px]" aria-hidden="true">
          {bars.map((height, index) => (
            <span key={index} className="w-[3px] rounded-full bg-current" style={{ height: `${Math.round(height * 20)}px` }} />
          ))}
        </span>
      )}
      <span role={shown ? 'alert' : 'status'} className={`min-w-0 flex-1 truncate text-sm ${shown ? 'text-state-error-fg' : ''}`} title={status}>
        {status}
      </span>
      <button
        type="button"
        className="rounded-md p-1 text-text-secondary hover:bg-surface-hover hover:text-text-primary"
        aria-label={t('systemDictation.stop')}
        title={t('systemDictation.stop')}
        onMouseDown={event => event.preventDefault()}
        onClick={() => {
          closingRef.current = true;
          if (state === 'listening') stop();
          else close();
        }}
      >
        <XMarkIcon className="h-4 w-4" aria-hidden="true" />
      </button>
    </div>
  );
}
