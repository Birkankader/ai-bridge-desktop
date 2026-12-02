import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import toast from 'react-hot-toast';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useChatHarness } from '@/hooks/useChatHarness';
import { useTranslation } from '@/i18n';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { isEngineEventEnvelope, MessageType, type CanvasDocument, type CanvasKind } from '@/shared';
import { insertIntoComposer } from '../ChatInput/composerEvents';
import { MessageMarkdown } from '../performance/MessageMarkdown';
import { PanelChrome } from './PanelChrome';
import { canvasSelectionForComposer, codeAsMarkdown, focusCanvas, openCanvasInBrowser, useCanvasFocus } from './canvasStore';
import { addToNotes } from './notesStore';
import { openPanel, readPanelHeight, setPanelOpen, usePanelOpen } from './panelState';

/**
 * Hears the agent write on this chat's canvas and brings the Canvas tab forward: drawn by every chat
 * page, so the tab opens on the agent's first document even when the side dock was never opened.
 * A panel the user has open is not taken away; the tab shows the document when they come to it.
 */
export function CanvasWatcher() {
  const { subscribe } = useBridgeContext();
  const sessionId = useSessionContextOrNull()?.currentSessionId ?? null;
  useEffect(() => {
    if (!sessionId) return undefined;
    return subscribe(MessageType.ENGINE_EVENT, (message) => {
      if (!isEngineEventEnvelope(message.payload) || message.payload.sessionId !== sessionId) return;
      const event = message.payload.event;
      if (event.type !== 'canvas_updated') return;
      focusCanvas(sessionId, event.canvasId);
      const shown = openPanel();
      if (shown === null) setPanelOpen('canvas', true);
    });
  }, [subscribe, sessionId]);
  return null;
}

/** The selection inside the canvas: of the editor's text, or of the document as it is shown. */
function selectionIn(container: HTMLElement | null, editor: HTMLTextAreaElement | null): string {
  if (editor && document.activeElement === editor) {
    return editor.value.slice(editor.selectionStart, editor.selectionEnd);
  }
  const selection = document.getSelection();
  if (!container || !selection || selection.isCollapsed || !container.contains(selection.anchorNode) || !container.contains(selection.focusNode)) return '';
  return selection.toString();
}

function DocumentView({ document: doc, workingDir }: { document: CanvasDocument; workingDir: string | null }) {
  const { t } = useTranslation('chat');
  if (doc.kind === 'html') {
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        <p className="m-0 shrink-0 border-b border-border-subtle px-3 py-1 text-caption text-text-tertiary">{t('canvas.htmlNote')}</p>
        {/* The page's own text is shown with no scripts, no forms and no reach into the app. */}
        <iframe title={doc.title} sandbox="" srcDoc={doc.content} className="min-h-0 flex-1 border-0 bg-white" />
      </div>
    );
  }
  const markdown = doc.kind === 'code' ? codeAsMarkdown(doc.content, doc.language) : doc.content;
  return (
    <div className="canvas-document min-h-0 flex-1 select-text overflow-y-auto px-4 py-3 text-body text-text-primary">
      {doc.content.trim()
        ? <MessageMarkdown content={markdown} isStreaming={false} workingDirectory={workingDir} />
        : <p className="m-0 text-label text-text-tertiary">{t('canvas.emptyDocument')}</p>}
    </div>
  );
}

/**
 * The Canvas tab of a built-in chat: the documents the agent writes with `canvas_write` and
 * `canvas_edit`, which the user reads, edits and takes versions back of here. Selected text goes to
 * the composer as a question about that part, or to the notes. The agent sees an edit of the user's
 * when it reads the document again; it cannot write over one it has not read.
 */
export function CanvasPanel() {
  const { t } = useTranslation('chat');
  const open = usePanelOpen('canvas');
  const [opened, setOpened] = useState(open);
  if (open && !opened) setOpened(true);
  if (opened) return <CanvasPanelBody open={open} />;
  // Nothing is asked of the core until the tab is first opened.
  return (
    <div className="hidden">
      <PanelChrome id="canvas" title={t('canvas.title')} height={0} onHeight={() => {}} onClose={() => setPanelOpen('canvas', false)}>{null}</PanelChrome>
    </div>
  );
}

function CanvasPanelBody({ open }: { open: boolean }) {
  const { t, i18n } = useTranslation('chat');
  const { send, subscribe } = useBridgeContext();
  const session = useSessionContextOrNull();
  const sessionId = session?.currentSessionId ?? null;
  const workingDir = session?.workingDirectory ?? null;
  const native = useChatHarness() === 'native';
  const [height, setHeight] = useState(() => readPanelHeight('canvas'));
  const opened = true;
  const focus = useCanvasFocus();
  const { confirmDialog, confirm } = useConfirmDialog();

  const [documents, setDocuments] = useState<CanvasDocument[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [error, setError] = useState('');
  const [editing, setEditing] = useState<{ id: string | null; title: string; content: string; kind: CanvasKind; language: string; baseVersion?: number } | null>(null);
  const [saving, setSaving] = useState(false);
  const [selection, setSelection] = useState('');
  const view = useRef<HTMLDivElement>(null);
  const editor = useRef<HTMLTextAreaElement>(null);
  const generation = useRef(0);

  const load = useCallback(() => {
    if (!sessionId || !workingDir || !native) {
      setDocuments([]);
      return;
    }
    const asked = ++generation.current;
    send<{ documents?: CanvasDocument[] }>(MessageType.GET_CANVAS, { workingDir, sessionId })
      .then((answer) => {
        if (asked !== generation.current) return;
        setDocuments(answer?.documents ?? []);
        setError('');
      })
      .catch((reason: unknown) => {
        if (asked === generation.current) setError(reason instanceof Error ? reason.message : String(reason));
      });
  }, [send, sessionId, workingDir, native]);

  // A chat of its own: what another chat had open is not this one's.
  useEffect(() => {
    setEditing(null);
    setSelected(null);
    setDocuments([]);
  }, [sessionId]);

  useEffect(() => {
    if (opened) load();
  }, [opened, load]);

  useEffect(() => {
    if (!opened || !sessionId) return undefined;
    const offEngine = subscribe(MessageType.ENGINE_EVENT, (message) => {
      if (isEngineEventEnvelope(message.payload) && message.payload.sessionId === sessionId && message.payload.event.type === 'canvas_updated') load();
    });
    const offChanged = subscribe(MessageType.CANVAS_CHANGED, (message) => {
      if ((message.payload as { sessionId?: string } | undefined)?.sessionId === sessionId) load();
    });
    const offLoaded = subscribe(MessageType.SESSION_LOADED, (message) => {
      if ((message.payload as { sessionId?: string } | undefined)?.sessionId === sessionId) load();
    });
    return () => { offEngine(); offChanged(); offLoaded(); };
  }, [opened, sessionId, subscribe, load]);

  // The document the agent just wrote comes forward, unless the user is in the middle of an edit.
  useEffect(() => {
    if (focus && focus.sessionId === sessionId && !editing) setSelected(focus.canvasId);
    // `editing` is read only when a new focus arrives.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focus, sessionId]);

  const current = useMemo(
    () => documents.find((doc) => doc.id === selected) ?? documents[documents.length - 1] ?? null,
    [documents, selected],
  );

  useEffect(() => {
    const update = () => setSelection(selectionIn(view.current, editor.current).trim());
    document.addEventListener('selectionchange', update);
    return () => document.removeEventListener('selectionchange', update);
  }, []);

  const startNew = () => {
    setEditing({ id: null, title: t('canvas.untitled'), content: '', kind: 'markdown', language: '' });
  };

  const startEdit = (doc: CanvasDocument) => {
    setEditing({ id: doc.id, title: doc.title, content: doc.content, kind: doc.kind, language: doc.language ?? '', baseVersion: doc.version });
  };

  const save = async () => {
    if (!editing || !sessionId || !workingDir) return;
    setSaving(true);
    try {
      const answer = await send<{ document?: CanvasDocument }>(MessageType.SAVE_CANVAS, {
        workingDir,
        sessionId,
        ...(editing.id ? { id: editing.id, baseVersion: editing.baseVersion } : {}),
        title: editing.title,
        content: editing.content,
        kind: editing.kind,
        language: editing.kind === 'code' ? editing.language : '',
      });
      if (answer?.document) setSelected(answer.document.id);
      setEditing(null);
      load();
    } catch (reason) {
      toast.error(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setSaving(false);
    }
  };

  const restore = async (doc: CanvasDocument, version: number) => {
    if (!sessionId || !workingDir) return;
    try {
      await send(MessageType.RESTORE_CANVAS_VERSION, { workingDir, sessionId, id: doc.id, version });
      toast.success(t('canvas.restored', { version }), { duration: 2000 });
      load();
    } catch (reason) {
      toast.error(reason instanceof Error ? reason.message : String(reason));
    }
  };

  const remove = async (doc: CanvasDocument) => {
    if (!sessionId || !workingDir) return;
    const ok = await confirm({ title: t('canvas.deleteTitle'), message: t('canvas.deleteMessage', { title: doc.title }), confirmLabel: t('canvas.delete'), variant: 'danger' });
    if (!ok) return;
    try {
      await send(MessageType.DELETE_CANVAS, { workingDir, sessionId, id: doc.id });
      setSelected(null);
      load();
    } catch (reason) {
      toast.error(reason instanceof Error ? reason.message : String(reason));
    }
  };

  const author = (by: string | undefined) => (by === 'user' ? t('canvas.byUser') : t('canvas.byAgent'));
  const when = (iso: string | undefined) => {
    const date = iso ? new Date(iso) : null;
    return date && !Number.isNaN(date.getTime()) ? date.toLocaleString(i18n.language, { dateStyle: 'short', timeStyle: 'short' }) : '';
  };

  const ready = native && !!sessionId && !!workingDir;

  const header = ready && !editing && documents.length > 0 && current ? (
    <div className="flex min-w-0 items-center gap-1.5">
      <Select
        value={current.id}
        options={documents.map((doc) => ({ value: doc.id, label: doc.title }))}
        onChange={setSelected}
        ariaLabel={t('canvas.pick')}
        className="min-w-0 max-w-[50%] flex-1"
      />
      <span className="shrink-0 text-caption text-text-tertiary" title={when(current.updatedAt)}>
        v{current.version} · {author(current.updatedBy)}
      </span>
      <span className="flex-1" />
      {current.history.length > 0 && (
        <Select
          value=""
          options={[
            { value: '', label: t('canvas.history'), italic: true },
            ...[...current.history].reverse().map((entry) => ({
              value: String(entry.version),
              label: t('canvas.versionLabel', { version: entry.version, author: author(entry.updatedBy), when: when(entry.updatedAt) }),
            })),
          ]}
          // Going back is a new version itself, so it can be undone the same way.
          onChange={(value) => { if (value) void restore(current, Number(value)); }}
          ariaLabel={t('canvas.history')}
          title={t('canvas.historyHint')}
          className="w-[96px] shrink-0"
        />
      )}
      <Button size="sm" variant="quiet" onClick={() => startEdit(current)}>{t('canvas.edit')}</Button>
      <Button size="sm" variant="quiet" onClick={startNew} title={t('canvas.new')} aria-label={t('canvas.new')}>+</Button>
    </div>
  ) : null;

  let body: ReactNode;
  if (!native) {
    body = <p className="m-0 p-3 text-label text-text-secondary">{t('canvas.nativeOnly')}</p>;
  } else if (!sessionId || !workingDir) {
    body = <p className="m-0 p-3 text-label text-text-secondary">{t('canvas.notStarted')}</p>;
  } else if (editing) {
    body = (
      <div className="flex min-h-0 flex-1 flex-col">
        <div className="flex shrink-0 flex-wrap items-center gap-1.5 border-b border-border-subtle px-2 py-1.5">
          <input
            value={editing.title}
            onChange={(event) => setEditing({ ...editing, title: event.target.value })}
            aria-label={t('canvas.titleLabel')}
            className="h-[26px] min-w-0 flex-1 rounded-[6px] border border-border-default bg-surface-base px-2 text-label text-text-primary focus:outline focus:outline-2 focus:outline-border-focus"
          />
          <Select
            value={editing.kind}
            options={(['markdown', 'code', 'html'] as const).map((kind) => ({ value: kind, label: t(`canvas.kind.${kind}`) }))}
            onChange={(kind) => setEditing({ ...editing, kind: kind as CanvasKind })}
            ariaLabel={t('canvas.kindLabel')}
            className="w-[110px]"
          />
          {editing.kind === 'code' && (
            <input
              value={editing.language}
              onChange={(event) => setEditing({ ...editing, language: event.target.value })}
              placeholder={t('canvas.language')}
              aria-label={t('canvas.language')}
              className="h-[26px] w-[96px] rounded-[6px] border border-border-default bg-surface-base px-2 text-label text-text-primary focus:outline focus:outline-2 focus:outline-border-focus"
            />
          )}
        </div>
        <textarea
          ref={editor}
          autoFocus
          spellCheck={editing.kind === 'markdown'}
          value={editing.content}
          onChange={(event) => setEditing({ ...editing, content: event.target.value })}
          onKeyDown={(event) => {
            if (event.key === 's' && (event.ctrlKey || event.metaKey)) { event.preventDefault(); void save(); }
            if (event.key === 'Escape') { event.stopPropagation(); setEditing(null); }
            if (event.key === 'Tab' && !event.shiftKey && editing.kind !== 'markdown') {
              event.preventDefault();
              const target = event.currentTarget;
              const at = target.selectionStart;
              const next = `${editing.content.slice(0, at)}  ${editing.content.slice(target.selectionEnd)}`;
              setEditing({ ...editing, content: next });
              requestAnimationFrame(() => target.setSelectionRange(at + 2, at + 2));
            }
          }}
          aria-label={t('canvas.editorLabel')}
          className="min-h-0 flex-1 resize-none border-0 bg-surface-base px-4 py-3 font-mono text-body-sm leading-relaxed text-text-primary focus:outline-none"
        />
        <div className="flex shrink-0 items-center justify-end gap-1.5 border-t border-border-subtle px-2 py-1.5">
          <span className="me-auto text-caption text-text-tertiary">{t('canvas.saveHint')}</span>
          <Button size="sm" variant="quiet" onClick={() => setEditing(null)}>{t('canvas.cancel')}</Button>
          <Button size="sm" variant="primary" disabled={saving || !editing.title.trim()} onClick={() => { void save(); }}>{t('canvas.save')}</Button>
        </div>
      </div>
    );
  } else if (!current) {
    body = (
      <div className="flex flex-1 flex-col items-start gap-2 p-4">
        {error && <p role="alert" className="m-0 text-label text-state-error-fg">{error}</p>}
        <p className="m-0 text-label text-text-secondary">{t('canvas.empty')}</p>
        <Button size="sm" onClick={startNew}>{t('canvas.new')}</Button>
      </div>
    );
  } else {
    body = (
      <div ref={view} className="flex min-h-0 flex-1 flex-col">
        {error && <p role="alert" className="m-0 px-3 pt-2 text-label text-state-error-fg">{error}</p>}
        {current.version !== current.seenVersion && current.updatedBy === 'user' && (
          <p className="m-0 shrink-0 border-b border-border-subtle px-3 py-1 text-caption text-text-tertiary">{t('canvas.unreadByAgent')}</p>
        )}
        <DocumentView document={current} workingDir={workingDir} />
        <div className="flex shrink-0 items-center gap-1.5 border-t border-border-subtle px-2 py-1.5">
          <Button size="sm" variant="quiet" onClick={() => { void navigator.clipboard.writeText(current.content).then(() => toast.success(t('canvas.copied'), { duration: 1500 })); }}>{t('canvas.copy')}</Button>
          <Button size="sm" variant="quiet" onClick={() => { void remove(current); }}>{t('canvas.delete')}</Button>
          {current.kind === 'html' && sessionId && workingDir && (
            <Button size="sm" variant="quiet" onClick={() => { void openCanvasInBrowser(send, { workingDir, sessionId, id: current.id }); }}>
              {t('canvas.openInBrowser')}
            </Button>
          )}
          <span className="flex-1" />
          <Button
            size="sm"
            variant="quiet"
            disabled={!selection}
            title={selection ? undefined : t('canvas.selectFirst')}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => addToNotes({ text: selection, source: { kind: 'canvas', title: current.title } })}
          >
            {t('canvas.addToNotes')}
          </Button>
          <Button
            size="sm"
            disabled={!selection}
            title={selection ? undefined : t('canvas.selectFirst')}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => {
              insertIntoComposer(canvasSelectionForComposer(current, selection));
              document.getSelection()?.removeAllRanges();
            }}
          >
            {t('canvas.ask')}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className={open ? 'contents' : 'hidden'}>
      <PanelChrome id="canvas" title={t('canvas.title')} height={height} onHeight={setHeight} onClose={() => setPanelOpen('canvas', false)} footer={header}>
        {opened && <div className="flex min-h-0 min-w-0 flex-1 flex-col">{body}</div>}
      </PanelChrome>
      {confirmDialog}
    </div>
  );
}
