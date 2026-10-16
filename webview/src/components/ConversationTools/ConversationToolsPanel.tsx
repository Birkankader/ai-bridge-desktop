import { useCallback, useEffect, useRef, useState } from 'react';
import { BookmarkIcon } from '@heroicons/react/24/outline';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { MessageType, type ConversationAnnotationPage, type ConversationSearchPage, type ConversationTarget } from '@/shared';
import { ConversationDialog } from './ConversationDialog';
import { CONVERSATION_ANNOTATIONS_CHANGED, ConversationAnnotationEditor } from './ConversationAnnotationButton';

export function ConversationToolsPanel({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation('aibridge');
  const { send } = useBridgeContext();
  const { workingDirectory, navigateToSession } = useSessionContext();
  const [tab, setTab] = useState<'search' | 'bookmarks'>('search');
  const [allProjects, setAllProjects] = useState(false);
  const [query, setQuery] = useState('');
  const [page, setPage] = useState<ConversationSearchPage | null>(null);
  const [annotations, setAnnotations] = useState<ConversationAnnotationPage | null>(null);
  const [annotationOffset, setAnnotationOffset] = useState(0);
  const [revision, setRevision] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [editing, setEditing] = useState<ConversationTarget | null>(null);
  const generation = useRef(0);
  const searchId = useRef<string | null>(null);

  const releaseSearch = useCallback(() => {
    const id = searchId.current;
    searchId.current = null;
    if (id) void send(MessageType.CANCEL_CONVERSATION_SEARCH, { searchId: id }).catch(() => {});
  }, [send]);
  const cancel = useCallback(() => {
    generation.current++;
    releaseSearch();
    setPage((current) => current?.nextCursor ? { ...current, nextCursor: null } : current);
    setBusy(false);
  }, [releaseSearch]);
  useEffect(() => () => { generation.current++; releaseSearch(); }, [releaseSearch]);
  useEffect(() => {
    // IDE-driven project changes can happen while the modal remains open.
    // A cursor and every displayed result belong to the original project scope.
    cancel();
    setPage(null); setAnnotations(null); setAnnotationOffset(0); setEditing(null); setError('');
  }, [workingDirectory, cancel]);
  useEffect(() => {
    const changed = () => setRevision((r) => r + 1);
    window.addEventListener(CONVERSATION_ANNOTATIONS_CHANGED, changed);
    return () => window.removeEventListener(CONVERSATION_ANNOTATIONS_CHANGED, changed);
  }, []);

  useEffect(() => {
    if (tab !== 'bookmarks') return;
    let alive = true;
    setBusy(true); setError('');
    void send<ConversationAnnotationPage>(MessageType.GET_CONVERSATION_ANNOTATIONS, {
      ...(allProjects ? {} : { workingDir: workingDirectory }), offset: annotationOffset, limit: 30,
    }).then((result) => { if (alive) setAnnotations(result); })
      .catch((e) => { if (alive) setError(e.message); })
      .finally(() => { if (alive) setBusy(false); });
    return () => { alive = false; };
  }, [send, tab, workingDirectory, allProjects, annotationOffset, revision]);

  const search = async (cursor?: string) => {
    if (busy || !workingDirectory || query.trim().length < 2) return;
    if (cursor && !searchId.current) return;
    if (!cursor) cancel();
    const current = ++generation.current;
    const id = searchId.current ?? crypto.randomUUID();
    searchId.current = id;
    setBusy(true); setError('');
    if (!cursor) setPage(null);
    try {
      let next = cursor;
      do {
        const result = await send<ConversationSearchPage>(MessageType.SEARCH_CONVERSATIONS, { searchId: id, query, workingDir: workingDirectory, allProjects, cursor: next, limit: 30 });
        if (generation.current !== current) return;
        setPage(result);
        next = result.nextCursor ?? undefined;
        if (!next) searchId.current = null;
        // Empty work slices continue automatically; the user can cancel between slices.
        if (result.results.length || !next) break;
      } while (generation.current === current);
    } catch (e) {
      if (generation.current === current) {
        releaseSearch();
        setPage((currentPage) => currentPage?.nextCursor ? { ...currentPage, nextCursor: null } : currentPage);
        setError(e instanceof Error ? e.message : String(e));
      }
    } finally { if (generation.current === current) setBusy(false); }
  };

  const openTarget = (target: ConversationTarget) => {
    cancel();
    navigateToSession(target.sessionId, target.workingDir, { messageUuid: target.messageUuid });
    onClose();
  };
  const close = useCallback(() => { cancel(); onClose(); }, [cancel, onClose]);
  const closeEditor = useCallback(() => setEditing(null), []);
  if (editing) return <ConversationAnnotationEditor target={editing} onClose={closeEditor} />;

  return <ConversationDialog title={t('conversationTools.title', { defaultValue: 'Search conversations and bookmarks' })} onClose={close}>
    <div className="shrink-0 space-y-3 border-b border-border-subtle p-4">
      <div className="flex items-center gap-2">
        <button type="button" aria-pressed={tab === 'search'} onClick={() => { cancel(); setTab('search'); }} className={`rounded-md px-3 py-1.5 text-sm ${tab === 'search' ? 'bg-surface-overlay font-medium' : 'text-text-secondary'}`}>{t('conversationTools.search', { defaultValue: 'Full-text search' })}</button>
        <button type="button" aria-pressed={tab === 'bookmarks'} onClick={() => { cancel(); setTab('bookmarks'); }} className={`rounded-md px-3 py-1.5 text-sm ${tab === 'bookmarks' ? 'bg-surface-overlay font-medium' : 'text-text-secondary'}`}>{t('conversationTools.bookmarks', { defaultValue: 'Bookmarks and notes' })}</button>
      </div>
      <label className="flex items-center gap-2 text-xs text-text-secondary"><input type="checkbox" checked={allProjects} onChange={(event) => { cancel(); setPage(null); setAnnotations(null); setAnnotationOffset(0); setAllProjects(event.target.checked); }} />{t('conversationTools.allProjects', { defaultValue: 'All projects in this Claude profile' })}</label>
      {tab === 'search' && <form className="flex gap-2" onSubmit={(event) => { event.preventDefault(); void search(); }}>
        <input value={query} maxLength={300} onChange={(event) => { cancel(); setPage(null); setQuery(event.target.value); }} aria-label={t('conversationTools.query', { defaultValue: 'Search messages, commands and outputs' })} placeholder={t('conversationTools.query', { defaultValue: 'Search messages, commands and outputs' })} className="min-w-0 flex-1 rounded-lg border border-border-default bg-surface-base px-3 py-2 text-sm" />
        {busy ? <button type="button" onClick={cancel} className="rounded-lg border border-border-default px-3 py-2 text-sm">{t('conversationTools.cancel', { defaultValue: 'Cancel' })}</button> : <button type="submit" disabled={!workingDirectory || query.trim().length < 2} className="rounded-lg bg-accent-primary px-3 py-2 text-sm text-text-inverse disabled:opacity-50">{t('conversationTools.find', { defaultValue: 'Search' })}</button>}
      </form>}
      {tab === 'search' && <p className="text-xs text-text-tertiary">{t('conversationTools.searchHint', { defaultValue: 'Exact phrase, ignoring case. Searches conversation text, tool commands and outputs on demand.' })}</p>}
    </div>
    <div className="min-h-24 space-y-2 overflow-auto p-3" aria-busy={busy}>
      {error && <p role="alert" className="p-2 text-sm text-state-error-fg">{error}</p>}
      {tab === 'search' && <>
        {page && <p role="status" className="px-2 text-xs text-text-tertiary">{t('conversationTools.progress', { defaultValue: '{{scanned}} conversations scanned · {{total}} discovered so far', scanned: page.scannedFiles, total: page.totalFiles })}{busy ? '…' : ''}</p>}
        {page?.results.map((result) => <div key={`${result.sessionId}:${result.sourceMessageUuid}`} className="flex items-start gap-2 rounded-lg border border-border-subtle p-3">
          <button type="button" className="min-w-0 flex-1 text-start" onClick={() => openTarget(result)}>
            <span className="block truncate text-sm font-medium">{result.title}</span>
            <span className="mt-1 block truncate text-xs text-text-tertiary">{result.workingDir} · {result.role}</span>
            <span className="mt-2 block whitespace-pre-wrap break-words text-sm text-text-secondary">{result.snippet}</span>
          </button>
          <button type="button" onClick={() => setEditing(result)} aria-label={t('conversationTools.annotation', { defaultValue: 'Bookmark and decision note' })} className="rounded p-1 text-text-secondary hover:bg-surface-overlay"><BookmarkIcon className="h-4 w-4" /></button>
        </div>)}
        {page && !busy && !page.results.length && !page.nextCursor && <p className="p-2 text-sm text-text-secondary">{t('conversationTools.noResults', { defaultValue: 'No matching conversation text.' })}</p>}
        {!!page?.skippedEntries && <p role="status" className="p-2 text-xs text-state-warning-fg">{t('conversationTools.skipped', { defaultValue: '{{count}} unreadable or oversized entries were skipped.', count: page.skippedEntries })}</p>}
        {page?.scopeTruncated && <p className="p-2 text-xs text-state-warning-fg">{t('conversationTools.scopeLimit', { defaultValue: 'Search resource limit reached. Narrow the project scope; very large conversations may be incomplete.' })}</p>}
        {!busy && page?.nextCursor && <button type="button" onClick={() => void search(page.nextCursor!)} className="w-full rounded-lg border border-border-default p-2 text-sm">{t('conversationTools.nextResults', { defaultValue: 'Next results' })}</button>}
      </>}
      {tab === 'bookmarks' && <>
        {annotations?.annotations.map((annotation) => <div key={`${annotation.workingDir}:${annotation.sessionId}:${annotation.messageUuid}`} className="rounded-lg border border-border-subtle p-3">
          <button type="button" className="block w-full text-start" onClick={() => openTarget(annotation)}>
            <span className="block text-sm font-medium">{annotation.bookmarked ? '★ ' : ''}{annotation.note || t('conversationTools.savedMessage', { defaultValue: 'Bookmarked message' })}</span>
            <span className="mt-1 block truncate text-xs text-text-tertiary">{annotation.workingDir} · {annotation.sessionId}</span>
          </button>
          <button type="button" onClick={() => setEditing(annotation)} className="mt-2 text-xs text-text-link">{t('conversationTools.editNote', { defaultValue: 'Edit bookmark or note' })}</button>
        </div>)}
        {!busy && annotations?.annotations.length === 0 && <p className="p-2 text-sm text-text-secondary">{t('conversationTools.noBookmarks', { defaultValue: 'No saved messages yet. Use the bookmark action beside a message.' })}</p>}
        <div className="flex gap-2">{annotationOffset > 0 && <button type="button" onClick={() => setAnnotationOffset(Math.max(0, annotationOffset - 30))} className="rounded border border-border-default px-3 py-2 text-sm">{t('conversationTools.previous', { defaultValue: 'Previous' })}</button>}{annotations?.nextOffset != null && <button type="button" onClick={() => setAnnotationOffset(annotations.nextOffset!)} className="rounded border border-border-default px-3 py-2 text-sm">{t('conversationTools.nextResults', { defaultValue: 'Next results' })}</button>}</div>
      </>}
    </div>
  </ConversationDialog>;
}
