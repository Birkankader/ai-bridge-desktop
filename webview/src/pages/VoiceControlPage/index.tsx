import type { TFunction } from 'i18next';
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import {
  ArrowPathIcon, CheckCircleIcon, ChevronDownIcon, ClipboardDocumentIcon, Cog6ToothIcon, ExclamationCircleIcon, EyeIcon, MicrophoneIcon, PauseIcon, PencilSquareIcon, PlayIcon, StopIcon, WrenchScrewdriverIcon, WindowIcon, XMarkIcon,
} from '@heroicons/react/20/solid';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { Tabs } from '@/components/Tabs';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { isEcho, SpokenReply } from './spokenReply';
import { stepText } from './stepText';
import { VOICE_MODES, type VoiceCheck, type VoiceLogEntry, type VoicePhase, type VoiceSession, type VoiceState } from './types';
import { useVoice } from './useVoice';
import { useVoiceSettings } from './useVoiceSettings';
import { VoicePlayer } from './voicePlayer';
import './voiceControl.css';

/** How long a line such as "not said to me" stays. */
const NOTE_MS = 5_000;

function megabytes(bytes: number): string {
  return String(Math.round(bytes / 1_000_000));
}

/** What the bar says about the moment, in one line. */
function useHeadline(session: VoiceSession | null, voice: ReturnType<typeof useVoice>, muted: boolean, hears: boolean, aloud: boolean): string {
  const { t } = useTranslation('voice');
  const phase: VoicePhase = session?.phase ?? 'idle';
  if (voice.held) return t('bar.held');
  if (phase === 'asking') return t('bar.asking');
  if (phase === 'paused') return t('bar.paused');
  if (phase === 'yielding') return t('bar.yielding');
  if (phase === 'recording') return t('bar.recording');
  if (phase === 'waiting') return stepText(t, session?.step) || t('bar.waiting');
  if (phase === 'acting') return stepText(t, session?.step) || t('bar.acting');
  if (voice.speaking) return t('bar.hearing');
  if (aloud && ['idle', 'thinking'].includes(phase)) return t('bar.speaking');
  if (voice.reading) return t('bar.reading');
  if (phase === 'thinking') return t('bar.thinking');
  if (session?.learning) return t('bar.learning', { name: session.learning.name, count: session.learning.steps });
  if (session?.dictating) return t('bar.dictating');
  if (!hears) return t('bar.ready');
  if (voice.asleep) return t('bar.asleep');
  return t(muted ? 'bar.muted' : 'bar.listening');
}

/** What went wrong, in the app's language when the core named it. */
function troubleText(t: TFunction<'voice'>, entry: VoiceLogEntry): string {
  return entry.code ? t(`trouble.${entry.code as 'no_model'}`, { defaultValue: entry.text ?? '' }) : entry.text ?? '';
}

function LogLine({ entry }: { entry: VoiceLogEntry }) {
  const { t } = useTranslation('voice');
  const text = entry.kind === 'did' ? stepText(t, entry.step)
    : entry.kind === 'note' ? t(`note.${entry.code as 'stopped'}`, { defaultValue: entry.code ?? '', text: entry.text ?? '' })
    : entry.kind === 'check' ? t('check.title')
    : entry.kind === 'error' ? troubleText(t, entry)
    : entry.text || (entry.kind === 'you' ? t('bar.byVoice') : '');
  return <li data-kind={entry.kind} title={text.length > 70 ? text : undefined}>{text}</li>;
}

/** The latest lines. The list scrolls, and a new line, which is the last one, comes into view. */
function Log({ entries }: { entries: VoiceLogEntry[] }) {
  const listRef = useRef<HTMLOListElement>(null);
  const newest = entries[entries.length - 1]?.id;
  useLayoutEffect(() => {
    const list = listRef.current;
    if (list) list.scrollTop = list.scrollHeight;
  }, [newest]);
  return <ol ref={listRef} className="voice-bar__log">{entries.map(entry => <LogLine key={entry.id} entry={entry} />)}</ol>;
}

/** What a self check found, with this window's own microphone at its start. */
function CheckLines({ parts, microphone }: { parts: VoiceCheck[]; microphone: VoiceCheck }) {
  const { t } = useTranslation('voice');
  return (
    <ul className="voice-bar__check" aria-label={t('check.title')}>
      {[microphone, ...parts].map(({ part, ok, detail, ms }) => (
        <li key={part} data-ok={ok}>
          {ok ? <CheckCircleIcon aria-hidden="true" /> : <ExclamationCircleIcon aria-hidden="true" />}
          <span>
            <strong>{t(`check.${part}`)}</strong> {t(ok ? 'check.ok' : 'check.bad')}
            {detail && ` · ${detail}`}{ok && ms > 0 && ` · ${t('check.ms', { ms })}`}
          </span>
        </li>
      ))}
    </ul>
  );
}

/**
 * The voice control bar (`/voice-control`): a small window over every program. It listens, sends what
 * was said to the core, and shows what is being done, with a way to stop it, answer it or write
 * instead of speaking. The core's session does the work; nothing is decided here.
 */
export function VoiceControlPage() {
  const { t, i18n } = useTranslation('voice');
  const { send, subscribe, isConnected } = useBridgeContext();
  const { data, save, install } = useVoiceSettings();
  const [state, setState] = useState<VoiceState | null>(null);
  const [startError, setStartError] = useState('');
  const [problem, setProblem] = useState('');
  const [muted, setMuted] = useState(false);
  const [writing, setWriting] = useState(false);
  const [draft, setDraft] = useState('');
  const [unfolded, setUnfolded] = useState(false);
  const [note, setNote] = useState('');
  const fieldRef = useRef<HTMLInputElement>(null);
  const language = i18n.language.slice(0, 2);
  const config = data?.config;
  const session = state?.session ?? null;
  const reply = useMemo(() => new SpokenReply(), []);
  /** The live model's voice; when it was last heard, null while it speaks. */
  const [aloud, setAloud] = useState(false);
  const aloudAt = useRef<number | null>(0);
  const player = useMemo(() => new VoicePlayer(speaks => {
    aloudAt.current = speaks ? null : Date.now();
    setAloud(speaks);
  }), []);
  useEffect(() => {
    player.hush(false);
    return () => player.close();
  }, [player]);

  const control = useCallback((action: string, more: Record<string, unknown> = {}) => {
    send(MessageType.CONTROL_VOICE, { action, ...more }).catch((failure: unknown) => {
      setProblem(failure instanceof Error ? failure.message : String(failure));
    });
  }, [send]);

  const start = useCallback(() => {
    setStartError('');
    send<VoiceState>(MessageType.START_VOICE_CONTROL, {}).then(setState, (failure: unknown) => {
      setStartError(failure instanceof Error ? failure.message : String(failure));
    });
  }, [send]);
  useEffect(() => { if (isConnected) start(); }, [isConnected, start]);

  const say = useCallback((text: string, spoken: boolean, beganAt = Date.now(), endedAt = Date.now()) => {
    setProblem('');
    const ago = (at: number) => Math.max(0, Date.now() - at);
    send<{ taken: boolean }>(MessageType.SEND_VOICE_COMMAND, { text, spoken, beganAgoMs: ago(beganAt), endedAgoMs: ago(endedAt) })
      .then(answer => { if (!answer.taken) setNote(t('bar.noWakeWord', { word: config?.wakeWord ?? '' })); })
      .catch((failure: unknown) => setProblem(failure instanceof Error ? failure.message : String(failure)));
  }, [send, t, config?.wakeWord]);

  const lastSaid = [...session?.log ?? []].reverse().find(entry => entry.kind === 'said');
  const ownVoice = (text: string) => reply.hears(text)
    || ((aloudAt.current === null || Date.now() - aloudAt.current < 4_000) && isEcho(text, lastSaid?.text ?? ''));

  const speechReady = state?.speechReady ?? false;
  const live = state?.live ?? false;
  const hears = speechReady || live;
  const voice = useVoice(Boolean(state?.open) && hears && !muted, speechReady, language, config?.microphone ?? '', {
    // The core knows of speech for a live model from the speech itself.
    onBegin(toLive) {
      player.hush(true);
      if (!toLive) control('listening');
    },
    onOver() { player.hush(false); },
    // Words answer a question, are typed or are learned; while something runs they are enough too.
    toLive: () => live && (!speechReady || (session?.phase === 'idle' && !session.question && !session.dictating && !session.learning)),
    needsWords: () => Boolean(config?.wakeWord),
    // An answer is awaited, and what is typed or learned is taken as it comes.
    mayGoOn: () => !session?.question && !session?.dictating && !session?.learning,
    isEcho: ownVoice,
    onLive(taken) {
      reply.stop();
      setProblem('');
      if (!taken && config?.wakeWord) setNote(t('bar.noWakeWord', { word: config.wakeWord }));
    },
    onWords(text, beganAt, endedAt) {
      if (ownVoice(text)) return;
      reply.stop();
      say(text, true, beganAt, endedAt);
    },
    onProblem: setProblem,
    onClaps() {
      if (!config?.clapStop) return false;
      player.stop();
      if (session && session.phase !== 'idle') control('stop');
      return true;
    },
  });
  const { hold, release, guard } = voice;
  useEffect(() => guard(aloud), [guard, aloud]);

  useEffect(() => subscribe(MessageType.VOICE_CONTROL_EVENT, message => {
    const payload = message.payload as Partial<VoiceState> & { talk?: 'down' | 'up' } | undefined;
    if (payload?.talk) {
      if (payload.talk === 'down') { reply.stop(); hold(); } else release();
    } else if (payload && 'open' in payload) setState(payload as VoiceState);
  }), [subscribe, hold, release, reply]);
  useEffect(() => subscribe(MessageType.PLAY_VOICE_AUDIO, message => {
    const { audio, stop } = (message.payload ?? {}) as { audio?: string; stop?: boolean };
    if (stop) player.stop();
    else if (audio) player.play(audio);
  }), [subscribe, player]);

  // The app speaks its answers when the user asked for that; a live model did so itself.
  const saidId = useRef<number | null>(null);
  useEffect(() => {
    if (!lastSaid || saidId.current === lastSaid.id) return;
    saidId.current = lastSaid.id;
    if (config?.speak && !lastSaid.spoken) reply.say(lastSaid.text ?? '', language);
  }, [lastSaid, config?.speak, language, reply]);
  useEffect(() => { if (session?.phase === 'thinking' || !config?.speak) reply.stop(); }, [session?.phase, config?.speak, reply]);
  useEffect(() => () => reply.stop(), [reply]);

  useEffect(() => {
    if (!note) return undefined;
    const timer = window.setTimeout(() => setNote(''), NOTE_MS);
    return () => window.clearTimeout(timer);
  }, [note]);

  // The window is as large as the card.
  const cardRef = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    document.documentElement.classList.add('voice-control-window');
    return () => document.documentElement.classList.remove('voice-control-window');
  }, []);
  useEffect(() => {
    const card = cardRef.current;
    if (!card || !isConnected || typeof ResizeObserver === 'undefined') return undefined;
    let last = '';
    const fit = () => {
      const { width, height } = card.getBoundingClientRect();
      const size = `${Math.ceil(width)}x${Math.ceil(height)}`;
      if (size === last || height === 0) return;
      last = size;
      void send(MessageType.RESIZE_VOICE_CONTROL, { width: Math.ceil(width), height: Math.ceil(height) }).catch(() => undefined);
    };
    const observer = new ResizeObserver(fit);
    observer.observe(card);
    return () => observer.disconnect();
  }, [send, isConnected]);

  const focusWindow = useCallback((focused: boolean) => (
    send(MessageType.FOCUS_VOICE_CONTROL, { focused }).catch(() => undefined)
  ), [send]);
  const write = () => {
    setWriting(true);
    void focusWindow(true).then(() => fieldRef.current?.focus());
  };
  const stopWriting = () => {
    setWriting(false);
    setDraft('');
    void focusWindow(false);
  };
  const submit = () => {
    const text = draft.trim();
    if (!text) return;
    setDraft('');
    // The program the user meant is in front again before anything is done.
    void focusWindow(false).then(() => say(text, false));
  };

  const close = () => { void send(MessageType.CLOSE_VOICE_CONTROL, {}).catch(() => undefined); };
  const headline = useHeadline(session, voice, muted, hears, aloud);
  const phase = session?.phase ?? 'idle';
  const working = !['idle', 'learning'].includes(phase);
  const question = session?.question ?? null;
  const speech = data?.speech;
  const model = state?.speechModel ?? 'small';
  const modelSize = speech?.models.find(entry => entry.name === model)?.size ?? 0;
  const installing = speech?.installing ?? null;
  const microphoneProblem = voice.problem === 'denied' ? t('bar.denied')
    : voice.problem === 'no-microphone' ? t('bar.noMicrophone') : voice.problem;
  const latest = session?.log[session.log.length - 1];
  // The helper ended and the core did not get it to run again.
  const ended = startError || (state && !state.open ? t('bar.ended') : '');
  const trouble = ended || problem || microphoneProblem
    || (latest?.kind === 'error' ? troubleText(t, latest) : '');
  const line = note || (latest?.kind === 'note' ? t(`note.${latest.code as 'stopped'}`, { defaultValue: '', text: latest.text ?? '' }) : '');
  // What went wrong is also the command's answer; it is said once, as the trouble.
  const answer = !working && !line && latest?.kind !== 'error' ? session?.answer ?? '' : '';
  const checked = !working && latest?.kind === 'check' ? latest.parts : undefined;
  const orb = voice.speaking || voice.held ? 'hearing' : working ? phase : muted || voice.asleep || !hears ? 'muted' : 'listening';

  const micLabel = t(muted || voice.asleep ? 'bar.unmute' : 'bar.mute');
  const toggleMicrophone = () => {
    if (voice.asleep) {
      voice.wakeUp();
      setMuted(false);
    } else setMuted(value => !value);
  };

  const icon = (label: string, onClick: () => void, child: ReactNode, pressed?: boolean) => (
    <button type="button" className={ICON_BUTTON_CLASS} aria-label={label} title={label} aria-pressed={pressed}
      onMouseDown={event => event.preventDefault()} onClick={onClick}>
      {child}
    </button>
  );

  return (
    <div ref={cardRef} className="voice-bar" data-phase={phase} data-skin={config?.skin ?? 'app'} data-testid="voice-control">
      <div className="voice-bar__card">
        <div className="voice-bar__row" data-window-drag onPointerDown={event => {
          // The window has no title bar of its own; its empty space moves it.
          if (event.button !== 0 || (event.target as Element).closest('button, input')) return;
          void send(MessageType.WINDOW_START_DRAGGING, {}).catch(() => undefined);
        }}>
          <button type="button" className="voice-orb" data-orb={orb} aria-label={micLabel} title={micLabel} aria-pressed={!muted}
            style={{ '--voice-level': voice.level } as React.CSSProperties}
            onMouseDown={event => event.preventDefault()} onClick={toggleMicrophone}>
            <MicrophoneIcon aria-hidden="true" />
          </button>
          <div className="voice-bar__words">
            <span role="status" className="voice-bar__headline">{headline}</span>
            {session?.command && <span className="voice-bar__command" title={session.command}>{session.command}</span>}
          </div>
          {working && phase !== 'asking' && (session?.held
            ? icon(t('bar.resume'), () => control('resume'), <PlayIcon className="h-4 w-4" aria-hidden="true" />)
            : icon(t('bar.pause'), () => control('pause'), <PauseIcon className="h-4 w-4" aria-hidden="true" />))}
          {(working || aloud || (session?.queue.length ?? 0) > 0)
            && icon(t('bar.stop'), () => control('stop'), <StopIcon className="h-4 w-4 text-state-error-fg" aria-hidden="true" />)}
          {icon(t('bar.write'), () => (writing ? stopWriting() : write()), <PencilSquareIcon className="h-4 w-4" aria-hidden="true" />, writing)}
          {icon(t(unfolded ? 'bar.fold' : 'bar.unfold'), () => setUnfolded(value => !value),
            <ChevronDownIcon className={`h-4 w-4 transition-transform ${unfolded ? 'rotate-180' : ''}`} aria-hidden="true" />, unfolded)}
          {icon(t('bar.close'), close, <XMarkIcon className="h-4 w-4" aria-hidden="true" />)}
        </div>

        {trouble && (
          <div role="alert" className="voice-bar__part voice-bar__trouble">
            <span>{trouble}</span>
            {ended && <Button size="sm" onClick={start}>{t('bar.tryAgain')}</Button>}
          </div>
        )}

        {state && !hears && (
          <div className="voice-bar__part voice-bar__setup">
            {installing ? (
              <>
                <span>{t('setup.downloading', { done: megabytes(installing.done), total: megabytes(installing.total) })}</span>
                <progress value={installing.done} max={Math.max(1, installing.total)} aria-label={t('setup.download')} />
              </>
            ) : state.speechLocal && speech?.available ? (
              <>
                <span>{t('setup.missing', { size: megabytes(modelSize) })}</span>
                <Button variant="primary" size="sm" onClick={() => void install(model)}>{t('setup.download')}</Button>
              </>
            ) : <span>{t('setup.noModel')}</span>}
            {speech?.error && !installing && <span role="alert" className="text-state-error-fg">{speech.error}</span>}
          </div>
        )}

        {question && (
          <div role="alertdialog" aria-label={t('question.title')} className="voice-bar__part voice-bar__question">
            <p>
              <strong>{t(`question.${question.effect as 'sends'}`, { defaultValue: t('question.none') })}</strong>
              {' '}{stepText(t, question.step)}
              {question.window && <span className="text-text-tertiary"> · {question.window}</span>}
            </p>
            <div className="flex items-center gap-2">
              <Button variant="primary" size="sm" onClick={() => control('yes', { id: question.id })}>{t('question.yes')}</Button>
              <Button size="sm" onClick={() => control('no', { id: question.id })}>{t('question.no')}</Button>
              <span className="text-caption text-text-tertiary">{t(question.clickOnly || !config?.confirmByVoice ? 'question.click' : 'question.say')}</span>
            </div>
          </div>
        )}

        {(answer || line) && !question && !checked && (
          <div className="voice-bar__part voice-bar__said">
            <p className={`voice-bar__answer ${line ? 'text-text-secondary' : ''}`}>{line || answer}</p>
            {answer && icon(t('bar.copyAnswer'), () => control('copy_answer'), <ClipboardDocumentIcon className="h-4 w-4" aria-hidden="true" />)}
          </div>
        )}

        {checked && (
          <div className="voice-bar__part">
            <CheckLines parts={checked} microphone={{ part: 'microphone', ok: !microphoneProblem && Boolean(voice.device), detail: microphoneProblem || voice.device || t(hears ? 'bar.muted' : 'check.noSpeech'), ms: 0 }} />
          </div>
        )}

        {(session?.watching || session?.oneWindow) && (
          <div className="voice-bar__part voice-bar__chips">
            {session.watching && (
              <span className="voice-bar__chip" title={session.watching}>
                <EyeIcon aria-hidden="true" /><span>{t('bar.watching', { text: session.watching })}</span>
                {icon(t('bar.watchingEnd'), () => control('stop_watching'), <XMarkIcon className="h-3.5 w-3.5" aria-hidden="true" />)}
              </span>
            )}
            {session.oneWindow && (
              <span className="voice-bar__chip" title={session.oneWindow}>
                <WindowIcon aria-hidden="true" /><span>{t('bar.oneWindow', { text: session.oneWindow })}</span>
                {icon(t('bar.oneWindowEnd'), () => control('all_windows'), <XMarkIcon className="h-3.5 w-3.5" aria-hidden="true" />)}
              </span>
            )}
          </div>
        )}

        {session?.learning && (
          <div className="voice-bar__part voice-bar__setup">
            <span>{t('learn.hint')}</span>
            <Button size="sm" onClick={() => say(t('learn.doneWord'), false)}>{t('learn.done')}</Button>
          </div>
        )}

        {session && session.queue.length > 0 && (
          <p className="voice-bar__part text-caption text-text-secondary">{t('bar.queued', { text: session.queue.map(text => text || t('bar.byVoice')).join(' · ') })}</p>
        )}

        {writing && (
          <form className="voice-bar__part" onSubmit={event => { event.preventDefault(); submit(); }}>
            <input ref={fieldRef} type="text" value={draft} maxLength={4000} className="voice-bar__field"
              placeholder={t('bar.placeholder')} aria-label={t('bar.placeholder')}
              // After a command the other program has the keyboard; a click here takes it again.
              onPointerDown={() => { void focusWindow(true).then(() => fieldRef.current?.focus()); }}
              onChange={event => setDraft(event.target.value)}
              onKeyDown={event => { if (event.key === 'Escape') { event.preventDefault(); stopWriting(); } }} />
          </form>
        )}

        {unfolded && (
          <div className="voice-bar__part voice-bar__more">
            {config && (
              <Tabs look="segmented" size="sm" fill label={t('mode.label')} value={config.mode}
                items={VOICE_MODES.map(id => ({ id, label: t(`mode.${id}`), title: t(`mode.${id}Hint`) }))}
                onSelect={mode => void save({ mode }).catch((failure: unknown) => setProblem(String(failure)))} />
            )}
            {session && session.log.length > 0
              ? <Log entries={session.log.slice(-14)} />
              : <ul className="voice-bar__tries">{(['a', 'b', 'c', 'd'] as const).map(id => <li key={id}>{t(`tries.${id}`)}</li>)}</ul>}
            <div className="flex items-center gap-2">
              <Button variant="quiet" size="sm" onClick={() => control('clear')}><ArrowPathIcon className="h-3.5 w-3.5" aria-hidden="true" />{t('bar.clear')}</Button>
              <Button variant="quiet" size="sm" disabled={working} onClick={() => say(t('check.command'), false)}>
                <WrenchScrewdriverIcon className="h-3.5 w-3.5" aria-hidden="true" />{t('check.button')}
              </Button>
              <Button variant="quiet" size="sm" onClick={() => void send(MessageType.OPEN_SETTINGS, { path: '/settings/voice-control' }).catch(() => undefined)}>
                <Cog6ToothIcon className="h-3.5 w-3.5" aria-hidden="true" />{t('bar.settings')}
              </Button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
