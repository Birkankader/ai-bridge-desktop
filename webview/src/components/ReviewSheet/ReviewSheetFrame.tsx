import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { Portal } from '@/components/Portal';
import { layerZIndex, useDismissableLayer } from '@/components/Dialog';
import { useInert } from '@/components/useInert';
import { useTranslation } from '@/i18n';
import type { SessionFileChange } from '@/pages/ChatPage/changes/sessionChanges';
import { useChatStreamMessages } from '@/contexts/ChatStreamContext';
import { useChatWorkspace } from '@/contexts/WorkspacesContext';
import { groupFilesByProject } from '@/workspaces/groupByProject';
import { useGitStates } from '@/workspaces/useGitStates';
import { ProposalPane } from './ProposalPane';
import { ReadOnlyPane } from './ReadOnlyPane';
import { collectEditRecords, type EditRecord } from './editRecords';
import { REVIEW_SHEET_COMMAND_EVENT, type ReviewSheetCommand } from './reviewShortcuts';
import { closeReviewSheet, type ReviewSheetRequest } from './reviewSheetStore';
import { SheetContext, splitPath, type SheetContextValue, type SheetNav, type SheetPill, type SheetPillGroup } from './SheetParts';
import { useProposalQueue } from './useProposalQueue';
import './reviewSheet.css';

/**
 * Make the app behind the sheet inert while it is open: the conversation is
 * dimmed by the scrim, and here it also stops taking clicks, focus and screen
 * reader attention (board 2B). The shell is the only thing inerted, so toasts
 * and menus drawn outside it keep working. See {@link useInert} for why it is
 * declared before the layer hook.
 */
function useInertShell(): void {
  useInert(() => document.querySelector('[data-app-shell]'));
}

/** Step through the files with the keyboard: the shortcut arrives as an event (see reviewShortcuts). */
function useFileShortcuts(count: number, index: number, onSelect: (index: number) => void): void {
  useEffect(() => {
    const onCommand = (event: Event) => {
      const command = (event as CustomEvent<ReviewSheetCommand>).detail;
      if (command === 'next-file' && index < count - 1) onSelect(index + 1);
      else if (command === 'previous-file' && index > 0) onSelect(index - 1);
    };
    window.addEventListener(REVIEW_SHEET_COMMAND_EVENT, onCommand);
    return () => window.removeEventListener(REVIEW_SHEET_COMMAND_EVENT, onCommand);
  }, [count, index, onSelect]);
}

/**
 * The sheet itself (board 2B): a scrim over the whole window and a panel over
 * 72% of it from the inline-end side, full width in a narrow window.
 *
 * A modal dialog in every respect that matters: Escape and the scrim close it
 * (Escape first closes whatever is open inside it), focus is trapped while it
 * is open and returns to where it was on close, and the shell behind it is
 * inert. Closing never answers anything; a pending request stays open.
 */
export default function ReviewSheetFrame({ request }: { request: ReviewSheetRequest }) {
  const root = useRef<HTMLElement>(null);
  const titleId = useId();
  const escapeHandlers = useRef(new Set<() => boolean>());

  const registerEscape = useCallback((handler: () => boolean) => {
    escapeHandlers.current.add(handler);
    return () => {
      escapeHandlers.current.delete(handler);
    };
  }, []);

  // The most recently registered handler is the innermost open thing.
  const onEscape = useCallback(() => {
    for (const handler of [...escapeHandlers.current].reverse()) {
      if (handler()) return;
    }
    closeReviewSheet();
  }, []);

  useInertShell();
  const depth = useDismissableLayer({ root, onClose: onEscape, modal: true, initialFocus: root });
  // Expansion is view state: it changes how much room the same review has, not
  // what it shows or answers. Escape and focus ownership stay with the dialog.
  const [expanded, setExpanded] = useState(false);

  const context = useMemo<SheetContextValue>(
    () => ({
      titleId,
      registerEscape,
      close: closeReviewSheet,
      expanded,
      toggleExpanded: () => setExpanded((value) => !value),
    }),
    [titleId, registerEscape, expanded],
  );

  return (
    <Portal>
      <div className="review-sheet-layer" style={{ zIndex: layerZIndex(depth) }} data-testid="review-sheet">
        <div className="review-sheet-scrim" aria-hidden="true" data-testid="review-sheet-scrim" onClick={closeReviewSheet} />
        <section
          ref={root}
          role="dialog"
          aria-modal="true"
          aria-labelledby={titleId}
          tabIndex={-1}
          className="review-sheet"
          data-mode={request.mode}
          data-expanded={expanded || undefined}
        >
          <SheetContext.Provider value={context}>
            {request.mode === 'proposal' ? (
              <ProposalMode toolUseId={request.toolUseId} />
            ) : (
              <SessionMode files={request.files} focusPath={request.focusPath} />
            )}
          </SheetContext.Provider>
        </section>
      </div>
    </Portal>
  );
}

/** One pending edit, and the others waiting behind it. */
function ProposalMode({ toolUseId }: { toolUseId: string }) {
  const { t } = useTranslation('review');
  const queue = useProposalQueue(toolUseId);
  const index = Math.max(0, queue.ids.indexOf(queue.currentId));

  // Everything answered: nothing left to review, so the sheet is done.
  useEffect(() => {
    if (queue.ids.length === 0) closeReviewSheet();
  }, [queue.ids.length]);

  const nav = useMemo<SheetNav>(() => {
    const pills: SheetPill[] = queue.ids.map((id, position) => {
      const entry = queue.proposals.find((p) => p.toolUseId === id);
      const { name } = splitPath(entry?.filePath ?? id);
      return {
        key: id,
        label: name,
        title: entry?.filePath ?? id,
        added: entry?.added ?? 0,
        removed: entry?.removed ?? 0,
        tag: position > index ? t('files.next') : undefined,
      };
    });
    return { pills, index, onSelect: (i) => queue.select(queue.ids[i]) };
  }, [queue, index, t]);

  useFileShortcuts(queue.ids.length, index, nav.onSelect);

  return (
    <>
      {queue.ids.map((id) => (
        <ProposalPane
          key={id}
          toolUseId={id}
          nav={nav}
          active={id === queue.currentId}
          onResolved={() => queue.markResolved(id)}
        />
      ))}
    </>
  );
}

/** The edits already made: a file bar, and for the selected file its edits read-only. A pending file jumps to its proposal. */
function SessionMode({ files: changedFiles, focusPath }: { files: SessionFileChange[]; focusPath?: string }) {
  const { t } = useTranslation('review');
  const messages = useChatStreamMessages();

  // Files that span several projects of a workspace are grouped by project (board
  // 2E): the main project first, each group headed by its tag, branch and changes.
  const chatWorkspace = useChatWorkspace();
  const projectGroups = useMemo(() => {
    if (!chatWorkspace) return null;
    const groups = groupFilesByProject(changedFiles, chatWorkspace.projects);
    return groups.filter((group) => group.project !== null).length > 1 ? groups : null;
  }, [chatWorkspace, changedFiles]);
  const files = useMemo(() => (projectGroups ? projectGroups.flatMap((group) => group.files) : changedFiles), [projectGroups, changedFiles]);
  const git = useGitStates(
    useMemo(() => (projectGroups ? projectGroups.flatMap((group) => (group.project ? [group.project.path] : [])) : []), [projectGroups]),
    projectGroups !== null,
  );
  const pillGroups = useMemo<SheetPillGroup[] | undefined>(() => {
    if (!projectGroups) return undefined;
    let from = 0;
    return projectGroups.map((group) => {
      const entry: SheetPillGroup = {
        key: group.project?.path ?? '',
        project: group.project,
        from,
        count: group.files.length,
        git: group.project ? git.get(group.project.path) : undefined,
      };
      from += group.files.length;
      return entry;
    });
  }, [projectGroups, git]);

  const ids = useMemo(() => files.flatMap((file) => file.toolUseIds), [files]);
  const records = useMemo(() => collectEditRecords(messages, ids), [messages, ids]);

  const [selected, setSelected] = useState(() => Math.max(0, files.findIndex((file) => file.path === focusPath)));
  // Answered from the sheet, whether or not the result has reached the conversation yet.
  const [answered, setAnswered] = useState<ReadonlySet<string>>(new Set());

  const recordsOf = useCallback(
    (file: SessionFileChange): EditRecord[] =>
      file.toolUseIds.map((id) => records.get(id)).filter((record): record is EditRecord => !!record),
    [records],
  );

  const pendingIdOf = useCallback(
    (file: SessionFileChange): string | undefined => {
      const live = recordsOf(file).find((record) => record.status === 'pending' && !answered.has(record.toolUseId));
      if (live) return live.toolUseId;
      // The file was listed as pending but its call is not loaded here: the backend decides if there is a request.
      if (recordsOf(file).length === 0 && file.status === 'pending') {
        return file.toolUseIds.find((id) => !answered.has(id));
      }
      return undefined;
    },
    [recordsOf, answered],
  );

  const nav = useMemo<SheetNav>(
    () => ({
      pills: files.map((file) => {
        const own = recordsOf(file);
        const waiting = pendingIdOf(file) !== undefined;
        const declined = own.length > 0 && own.every((r) => r.status === 'declined' || r.status === 'failed');
        return {
          key: file.path,
          label: splitPath(file.path).name,
          title: file.path,
          added: file.added,
          removed: file.removed,
          tag: waiting ? t('files.waiting') : declined ? t('files.declined') : undefined,
        };
      }),
      index: selected,
      onSelect: setSelected,
      groups: pillGroups,
    }),
    [files, recordsOf, pendingIdOf, selected, t, pillGroups],
  );

  useFileShortcuts(files.length, selected, setSelected);

  const file = files[selected];
  useEffect(() => {
    if (!file) closeReviewSheet();
  }, [file]);
  if (!file) return null;

  const pendingId = pendingIdOf(file);
  const readOnly = <ReadOnlyPane file={file} records={recordsOf(file)} nav={nav} />;

  return pendingId ? (
    <ProposalPane
      key={pendingId}
      toolUseId={pendingId}
      nav={nav}
      active
      onResolved={() => setAnswered((prev) => new Set(prev).add(pendingId))}
      fallback={readOnly}
    />
  ) : (
    readOnly
  );
}
