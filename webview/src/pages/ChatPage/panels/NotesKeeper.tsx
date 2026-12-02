import { useEffect, useRef } from 'react';
import toast from 'react-hot-toast';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useTranslation } from '@/i18n';
import { MessageType, type NoteSource } from '@/shared';
import { ADD_TO_NOTES_EVENT, type AddToNotesDetail } from './notesStore';
import { setPanelOpen } from './panelState';

/**
 * Saves what "Add to notes" sends, in the folder this chat is in, with the chat it came from. Drawn
 * by every chat page, whether or not the Notes tab was ever opened; it draws nothing itself.
 */
export function NotesKeeper() {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  const session = useSessionContextOrNull();
  const current = useRef({ workingDir, sessionId: session?.currentSessionId ?? null, title: '' });
  const title = session?.sessions.find((row) => row.id === session.currentSessionId)?.title ?? '';
  current.current = { workingDir, sessionId: session?.currentSessionId ?? null, title };

  useEffect(() => {
    const onAdd = (event: Event) => {
      const detail = (event as CustomEvent<AddToNotesDetail>).detail;
      const text = detail?.text?.trim();
      const { workingDir: folder, sessionId, title: chatTitle } = current.current;
      if (!text) return;
      if (!folder) {
        toast.error(t('notes.noFolder'));
        return;
      }
      const source: NoteSource = {
        kind: detail.source?.kind ?? 'chat',
        ...(sessionId ? { sessionId } : {}),
        ...(detail.source?.title || chatTitle ? { title: detail.source?.title || chatTitle } : {}),
      };
      send(MessageType.SAVE_NOTE, { workingDir: folder, text, source })
        .then(() => {
          toast.success(
            (shown) => (
              <span className="flex items-center gap-2">
                {t('notes.added')}
                <button
                  type="button"
                  className="rounded px-1.5 py-0.5 text-label font-medium text-text-link hover:bg-surface-hover"
                  onClick={() => {
                    setPanelOpen('notes', true);
                    toast.dismiss(shown.id);
                  }}
                >
                  {t('notes.show')}
                </button>
              </span>
            ),
            { duration: 3000 },
          );
        })
        .catch((reason: unknown) => {
          toast.error(reason instanceof Error ? reason.message : String(reason));
        });
    };
    window.addEventListener(ADD_TO_NOTES_EVENT, onAdd);
    return () => window.removeEventListener(ADD_TO_NOTES_EVENT, onAdd);
  }, [send, t]);

  return null;
}
