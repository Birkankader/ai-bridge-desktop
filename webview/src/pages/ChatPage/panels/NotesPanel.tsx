import { useMemo, useState } from 'react';
import toast from 'react-hot-toast';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useTranslation } from '@/i18n';
import { Button } from '@/components/Button';
import { MessageType, type Note } from '@/shared';
import { insertIntoComposer } from '../ChatInput/composerEvents';
import { foldText } from '@/utils/textSearch';
import { MessageMarkdown } from '../performance/MessageMarkdown';
import { PanelChrome } from './PanelChrome';
import { noteForComposer, useNotes } from './notesStore';
import { readPanelHeight, setPanelOpen, usePanelOpen } from './panelState';

function when(iso: string, language: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '';
  return date.toLocaleString(language, { dateStyle: 'medium', timeStyle: 'short' });
}

function NoteCard({ note, workingDir }: { note: Note; workingDir: string }) {
  const { t, i18n } = useTranslation('chat');
  const { send } = useBridgeContext();
  const [editing, setEditing] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const source = note.source?.kind === 'agent'
    ? t('notes.source.agent')
    : note.source?.kind === 'user'
      ? t('notes.source.user')
      : note.source?.kind === 'canvas'
        ? t('notes.source.canvas', { title: note.source.title ?? '' })
        : note.source?.title || t('notes.source.chat');

  const save = async () => {
    if (editing === null) return;
    if (!editing.trim()) return;
    setBusy(true);
    try {
      await send(MessageType.SAVE_NOTE, { workingDir, id: note.id, text: editing });
      setEditing(null);
    } catch (reason) {
      toast.error(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    try {
      await send(MessageType.DELETE_NOTE, { workingDir, id: note.id });
      toast((shown) => (
        <span className="flex items-center gap-2">
          {t('notes.deleted')}
          <button
            type="button"
            className="rounded px-1.5 py-0.5 text-label font-medium text-text-link hover:bg-surface-hover"
            onClick={() => {
              toast.dismiss(shown.id);
              void send(MessageType.SAVE_NOTE, { workingDir, text: note.text, source: note.source?.kind === 'agent' ? { ...note.source, kind: 'user' } : note.source });
            }}
          >
            {t('notes.undo')}
          </button>
        </span>
      ), { duration: 5000 });
    } catch (reason) {
      toast.error(reason instanceof Error ? reason.message : String(reason));
    }
  };

  return (
    <li data-note={note.id} className="group rounded-[8px] border border-border-subtle bg-surface-raised px-3 py-2">
      {editing === null ? (
        <div className="notes-text min-w-0 select-text break-words text-body text-text-primary [&_p]:my-1">
          <MessageMarkdown content={note.text} isStreaming={false} workingDirectory={workingDir} />
        </div>
      ) : (
        <textarea
          autoFocus
          value={editing}
          onChange={(event) => setEditing(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) { event.preventDefault(); void save(); }
            if (event.key === 'Escape') { event.stopPropagation(); setEditing(null); }
          }}
          aria-label={t('notes.editLabel')}
          rows={Math.min(12, Math.max(3, editing.split('\n').length))}
          className="w-full resize-y rounded-[6px] border border-border-default bg-surface-base px-2 py-1.5 text-body text-text-primary focus:outline focus:outline-2 focus:outline-border-focus"
        />
      )}
      <div className="mt-1.5 flex flex-wrap items-center gap-1">
        <span className="me-auto min-w-0 truncate text-caption text-text-tertiary" title={note.source?.title}>
          {source} · {when(note.updatedAt, i18n.language)}
        </span>
        {editing === null ? (
          <>
            <Button size="sm" variant="quiet" onClick={() => insertIntoComposer(noteForComposer(note))}>{t('notes.toChat')}</Button>
            <Button size="sm" variant="quiet" onClick={() => { void navigator.clipboard.writeText(note.text).then(() => toast.success(t('notes.copied'), { duration: 1500 })); }}>{t('notes.copy')}</Button>
            <Button size="sm" variant="quiet" onClick={() => setEditing(note.text)}>{t('notes.edit')}</Button>
            <Button size="sm" variant="quiet" onClick={() => { void remove(); }}>{t('notes.delete')}</Button>
          </>
        ) : (
          <>
            <Button size="sm" variant="quiet" onClick={() => setEditing(null)}>{t('notes.cancel')}</Button>
            <Button size="sm" variant="primary" disabled={busy || !editing.trim()} onClick={() => { void save(); }}>{t('notes.save')}</Button>
          </>
        )}
      </div>
    </li>
  );
}

/**
 * The Notes tab: what the user kept from chats ("Add to notes" on selected text), wrote here, or
 * asked the built-in agent to note, for the folder this chat is in. Each note goes back into the
 * composer with one click. Nothing is loaded until the tab is first opened.
 */
export function NotesPanel() {
  const { t } = useTranslation('chat');
  const open = usePanelOpen('notes');
  const [opened, setOpened] = useState(open);
  if (open && !opened) setOpened(true);
  if (opened) return <NotesPanelBody open={open} />;
  // Nothing is asked of the core until the tab is first opened.
  return (
    <div className="hidden">
      <PanelChrome id="notes" title={t('notes.title')} height={0} onHeight={() => {}} onClose={() => setPanelOpen('notes', false)}>{null}</PanelChrome>
    </div>
  );
}

function NotesPanelBody({ open }: { open: boolean }) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const [height, setHeight] = useState(() => readPanelHeight('notes'));
  const opened = true;
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  const { notes, error, loading } = useNotes(workingDir, opened);
  const [draft, setDraft] = useState('');
  const [query, setQuery] = useState('');
  const [adding, setAdding] = useState(false);

  const shown = useMemo(() => {
    const words = foldText(query.trim());
    return words ? notes.filter((note) => foldText(note.text).includes(words)) : notes;
  }, [notes, query]);

  const add = async () => {
    if (!workingDir || !draft.trim()) return;
    setAdding(true);
    try {
      await send(MessageType.SAVE_NOTE, { workingDir, text: draft, source: { kind: 'user' } });
      setDraft('');
    } catch (reason) {
      toast.error(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setAdding(false);
    }
  };

  const search = (
    <input
      type="search"
      value={query}
      onChange={(event) => setQuery(event.target.value)}
      placeholder={t('notes.search')}
      aria-label={t('notes.search')}
      className="h-[24px] w-full rounded-[6px] border border-border-default bg-surface-base px-2 text-label text-text-primary focus:outline focus:outline-2 focus:outline-border-focus"
    />
  );

  return (
    <div className={open ? 'contents' : 'hidden'}>
      <PanelChrome id="notes" title={t('notes.title')} height={height} onHeight={setHeight} onClose={() => setPanelOpen('notes', false)} footer={search}>
        {opened && (
          <div className="flex min-h-0 min-w-0 flex-1 flex-col">
            {!workingDir ? (
              <p className="m-0 p-3 text-label text-text-secondary">{t('notes.noFolder')}</p>
            ) : (
              <>
                <div className="shrink-0 border-b border-border-subtle p-2">
                  <textarea
                    value={draft}
                    onChange={(event) => setDraft(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) { event.preventDefault(); void add(); }
                    }}
                    placeholder={t('notes.newPlaceholder')}
                    aria-label={t('notes.newLabel')}
                    rows={2}
                    className="w-full resize-y rounded-[6px] border border-border-default bg-surface-base px-2 py-1.5 text-body text-text-primary focus:outline focus:outline-2 focus:outline-border-focus"
                  />
                  <div className="mt-1 flex items-center justify-between gap-2">
                    <span className="text-caption text-text-tertiary">{t('notes.hint')}</span>
                    <Button size="sm" variant="primary" disabled={adding || !draft.trim()} onClick={() => { void add(); }}>{t('notes.add')}</Button>
                  </div>
                </div>
                <div className="min-h-0 flex-1 overflow-y-auto p-2">
                  {error && <p role="alert" className="m-0 mb-2 text-label text-state-error-fg">{error}</p>}
                  {!error && !loading && notes.length === 0 && (
                    <p className="m-0 p-1 text-label text-text-secondary">{t('notes.empty')}</p>
                  )}
                  {notes.length > 0 && shown.length === 0 && (
                    <p className="m-0 p-1 text-label text-text-secondary">{t('notes.noMatch')}</p>
                  )}
                  <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t('notes.title')}>
                    {shown.map((note) => <NoteCard key={note.id} note={note} workingDir={workingDir} />)}
                  </ul>
                </div>
              </>
            )}
          </div>
        )}
      </PanelChrome>
    </div>
  );
}
