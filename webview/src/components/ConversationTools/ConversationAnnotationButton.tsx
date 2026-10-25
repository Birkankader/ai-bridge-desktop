import { useCallback, useEffect, useRef, useState } from 'react';
import { BookmarkIcon } from '@heroicons/react/24/outline';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { MessageType, type ConversationAnnotation, type ConversationAnnotationPage, type ConversationTarget } from '@/shared';
import { ConversationDialog } from './ConversationDialog';

export const CONVERSATION_ANNOTATIONS_CHANGED = 'conversation-annotations-changed';

export function ConversationAnnotationEditor({ target, onClose }: { target: ConversationTarget; onClose: () => void }) {
  const { send } = useBridgeContext();
  const { t } = useTranslation('aibridge');
  const { workingDir, sessionId, messageUuid } = target;
  const targetKey = JSON.stringify([workingDir, sessionId, messageUuid]);
  const targetRef = useRef(targetKey);
  targetRef.current = targetKey;
  const generation = useRef(0);
  const [bookmarked, setBookmarked] = useState(false);
  const [note, setNote] = useState('');
  const [loading, setLoading] = useState(true);
  const [loadedTarget, setLoadedTarget] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const loaded = loadedTarget === targetKey;
  useEffect(() => {
    let alive = true;
    generation.current++;
    setLoadedTarget(null); setLoading(true); setSaving(false); setBookmarked(false); setNote(''); setError('');
    void send<ConversationAnnotationPage>(MessageType.GET_CONVERSATION_ANNOTATIONS, { workingDir, sessionId, messageUuid, limit: 1 })
      .then((page) => {
        if (!alive) return;
        setBookmarked(page.annotations[0]?.bookmarked ?? false);
        setNote(page.annotations[0]?.note ?? '');
        setLoadedTarget(targetKey);
        setLoading(false);
      }).catch((e) => { if (alive) { setError(String(e.message)); setLoading(false); } });
    // generation is a counter, not a DOM node: the cleanup must bump its latest value.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- see above
    return () => { alive = false; generation.current++; };
  }, [send, workingDir, sessionId, messageUuid, targetKey]);
  const save = async () => {
    if (!loaded || loading || saving) return;
    const operation = generation.current;
    const isCurrent = () => generation.current === operation && targetRef.current === targetKey;
    setSaving(true); setError('');
    try {
      const result = await send<{ annotation: ConversationAnnotation | null }>(MessageType.SAVE_CONVERSATION_ANNOTATION, { workingDir, sessionId, messageUuid, bookmarked, note });
      window.dispatchEvent(new CustomEvent(CONVERSATION_ANNOTATIONS_CHANGED, { detail: { ...target, annotation: result.annotation } }));
      if (isCurrent()) onClose();
    } catch (e) { if (isCurrent()) setError(e instanceof Error ? e.message : String(e)); }
    finally { if (isCurrent()) setSaving(false); }
  };
  return <ConversationDialog title={t('conversationTools.annotation', { defaultValue: 'Bookmark and decision note' })} onClose={onClose}>
    <form className="space-y-4 overflow-auto p-4" onSubmit={(e) => { e.preventDefault(); void save(); }}>
      <p className="truncate text-xs text-text-tertiary">{sessionId} · {messageUuid}</p>
      <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={bookmarked} onChange={(e) => setBookmarked(e.target.checked)} disabled={!loaded || loading || saving} />{t('conversationTools.bookmark', { defaultValue: 'Bookmark this message' })}</label>
      <label className="block text-sm">{t('conversationTools.note', { defaultValue: 'Decision note' })}
        <textarea value={note} maxLength={4000} onChange={(e) => setNote(e.target.value)} disabled={!loaded || loading || saving} rows={5} className="mt-2 w-full resize-y rounded-lg border border-border-default bg-surface-base p-3 text-sm" />
      </label>
      <p className="text-xs text-text-tertiary">{t('conversationTools.noteHint', { defaultValue: 'Saved separately from the conversation. Leave both fields empty to remove it.' })}</p>
      {error && <p role="alert" className="text-sm text-state-error-fg">{error}</p>}
      <button type="submit" disabled={!loaded || loading || saving} className="rounded-lg bg-accent-primary px-4 py-2 text-sm text-text-inverse disabled:opacity-50">{loading ? t('conversationTools.loading', { defaultValue: 'Loading…' }) : saving ? t('conversationTools.saving', { defaultValue: 'Saving…' }) : t('conversationTools.save', { defaultValue: 'Save' })}</button>
    </form>
  </ConversationDialog>;
}

/** Lazy per-message editor: no file reads or network requests just to render a message. */
export function ConversationAnnotationButton({ sessionId, messageUuid }: { sessionId: string; messageUuid: string }) {
  const { workingDirectory } = useSessionContext();
  const { t } = useTranslation('aibridge');
  const [open, setOpen] = useState(false);
  const close = useCallback(() => setOpen(false), []);
  if (!workingDirectory) return null;
  return <>
    <button type="button" onClick={event => { event.stopPropagation(); setOpen(true); }} aria-label={t('conversationTools.annotation', { defaultValue: 'Bookmark and decision note' })} title={t('conversationTools.annotation', { defaultValue: 'Bookmark and decision note' })} className="rounded p-1 text-text-tertiary hover:bg-surface-overlay hover:text-text-primary"><BookmarkIcon className="h-3.5 w-3.5" /></button>
    {open && <ConversationAnnotationEditor target={{ workingDir: workingDirectory, sessionId, messageUuid }} onClose={close} />}
  </>;
}
