import { WorkbenchMark } from '@/components/WorkbenchMark';
import { WindowControls } from '@/components/AppShell/WindowControls';
import { lazy, Suspense, useCallback, useEffect } from 'react';
// The same arrow CollapseToggle draws when collapsed, so the two states of this
// header do not disagree about which way it points.
import { ChevronUpIcon } from '@heroicons/react/20/solid';
import { useParams } from 'react-router-dom';
import { useTranslation } from '@/i18n';
import { useStaticDocumentTitle } from '@/hooks/useStaticDocumentTitle';
import { useProposalReview } from './useProposalReview';
import { SelectAllHunks } from './SelectAllHunks';
import { DiffUnavailable } from './DiffUnavailable';
import { useCloseDiffWindow } from './useCloseDiffWindow';
import { BaseChangedBanner } from './BaseChangedBanner';
import { CollapseToggle } from '../ChatPage/PromptPanelChrome/CollapseToggle';
import { useCollapsiblePanel } from '../ChatPage/PromptPanelChrome/useCollapsiblePanel';

/**
 * Loaded lazily because the renderer is large and most sessions never open this
 * page; paying for it up front would slow every chat down for a screen many
 * never see.
 */
const ReviewDiffSurface = lazy(() => import('../ChatPage/ReviewDiffSurface'));

interface Props {
  /**
   * The tool call to review. Read from the route when absent, which is the
   * ordinary case; passed in when the page is mounted as an overlay, where
   * there is no URL of its own.
   */
  toolUseId?: string;
  /** Dismiss an overlay. Absent when the page fills a window it can close. */
  onClose?: () => void;
  /**
   * Whether this page is drawn over a screen that is not its own.
   *
   * Decides one thing: whether the page may name the tab. See {@link diffTabTitle}
   * — an overlay must not, because the tab still belongs to the chat underneath.
   *
   * Separate from `onClose`, which both surfaces pass.
   */
  isOverlay?: boolean;
  /**
   * Told when the reviewer folds the diff away, or unfolds it again.
   *
   * A host that draws this page over another screen has to know: collapsed, the
   * page is a header and the rest of that screen is meant to be usable — read,
   * scrolled, clicked. The host is the only one that can stop covering it.
   * Absent for a page that fills a window of its own, where nothing is behind it.
   */
  onCollapsedChange?: (collapsed: boolean) => void;
}

/**
 * Review one proposed file edit, and answer the permission request behind it.
 *
 * A page of its own rather than a strip inside the chat: a diff needs room, and
 * inside the chat column it had none — it was capped at a fixed height, scrolled
 * inside that cap, and dropped to a single column below 720px. Here the window
 * is the size, so those compromises are gone.
 *
 * The page arrives with nothing but a tool-call id and fetches the rest, so it
 * needs no variants.
 */
export function DiffPage(props: Props) {
  const params = useParams<{ tool_use_id?: string }>();
  const toolUseId = props.toolUseId ?? params.tool_use_id ?? '';
  const { t } = useTranslation('chat');
  const closeWindow = useCloseDiffWindow();
  const close = props.onClose ?? closeWindow;
  const isOverlay = props.isOverlay ?? false;
  // Fold the diff away without answering, the way the approval and question
  // panels do — the request stays open, the screen behind it becomes readable.
  const { collapsed: wantsCollapse, toggle: toggleCollapsed } = useCollapsiblePanel();

  /*
   * Folding is an overlay's gesture only.
   *
   * The point of it is to uncover what the review is drawn over. A page filling
   * a window of its own — an editor tab, a browser tab — covers nothing, so
   * collapsing there just empties the window: a header on a blank screen, with
   * the diff it was showing gone and nothing revealed in its place.
   */
  const canCollapse = isOverlay;
  const collapsed = canCollapse && wantsCollapse;

  // "Becomes readable" is not this page's to deliver: whatever is behind it is
  // covered by the host, so the host is told and gets out of the way.
  const { onCollapsedChange } = props;
  useEffect(() => {
    onCollapsedChange?.(collapsed);
  }, [collapsed, onCollapsedChange]);

  // Fetching the change, the reviewer's decisions and typing, and answering all
  // live in one hook, shared with the review sheet.
  const {
    preview,
    loading,
    resolving,
    fileName,
    baseChanged,
    edited,
    baseKey,
    decisions,
    canPickHunks,
    resetHunk,
    resolve: answer,
  } = useProposalReview(toolUseId, close);
  const resolve = useCallback(
    (keepEdits: boolean, allowAllEditsThisSession = false) => {
      void answer(keepEdits, allowAllEditsThisSession);
    },
    [answer],
  );

  /*
   * Name the window after the file being reviewed.
   *
   * The window title is document.title. Without this the window wore the raw URL.
   *
   * The file name is not known at open time — the window is addressed by tool call
   * and fetches the rest — so the label starts generic and narrows once the
   * change arrives, the way a chat tab does when its conversation is named.
   */
  useStaticDocumentTitle(diffTabTitle(fileName, isOverlay));

  if (loading) {
    return (
      <div className="flex h-full w-full items-center justify-center">
        <span className="text-text-tertiary text-sm">{t('reviewDiff.loading')}</span>
      </div>
    );
  }

  // Answered while we were fetching, opened twice, or reloaded long after the
  // fact. Either way there is no question left to put on screen.
  if (!preview) return <DiffUnavailable onClose={close} />;

  return (
    // Collapsed, the page is only as tall as its header, so a host that sizes
    // itself to this — the browser overlay — shrinks with it. Expanded it takes
    // the height it is given, whether that is a window or an overlay's ceiling.
    <div className={`workbench-diff flex w-full min-h-0 flex-col bg-bg-primary ${collapsed ? '' : 'h-full flex-1'}`}>
      {/*
        Collapsed, the whole bar expands the diff again — the chevron is a hint
        about what will happen, not the only thing that can be hit. A one-line
        strip is a small target to ask someone to aim at, and there is nothing
        else in the bar to hit by mistake once the controls are hidden.
      */}
      <header
        data-window-drag
        className={`workbench-diff-header flex shrink-0 items-center justify-between gap-4 border-b border-border-default ${
          collapsed ? 'cursor-pointer px-4 py-1.5 hover:bg-surface-hover' : 'h-[44px] ps-4 pe-0'
        }`}
        // Collapsed the bar IS the control, so it carries the role and the name
        // the chevron used to — otherwise the only way back would be a strip
        // with nothing announcing what it does, reachable by mouse alone.
        {...(collapsed
          ? {
              role: 'button',
              tabIndex: 0,
              'aria-expanded': false,
              'aria-label': t('promptPanel.expand'),
              onClick: toggleCollapsed,
              onKeyDown: (e: React.KeyboardEvent) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  toggleCollapsed();
                }
              },
            }
          : {})}
      >
        <span className="flex min-w-0 items-center gap-1">
          <WorkbenchMark />
          {/* Collapsed the header owns the click, so the button would be a
              button inside a clickable bar — two hit targets doing one thing.
              Left as the arrow alone, which is what it was drawing anyway. */}
          {collapsed && (
            <ChevronUpIcon className="h-4 w-4 shrink-0 text-text-tertiary" aria-hidden />
          )}
          {/* Absent where folding does nothing: a control that cannot act is
              worse than none, and this one would look like the diff is about to
              go somewhere. */}
          {canCollapse && !collapsed && (
            <CollapseToggle collapsed={collapsed} onToggle={toggleCollapsed} />
          )}
          <span
            className="truncate text-sm font-medium text-text-primary"
            title={preview.filePath}
          >
            {`${DIFF_TITLE_PREFIX}: ${fileName}`}
          </span>
        </span>
        {/* A review window of its own has the same title bar as every other window. */}
        {!isOverlay && !props.onClose && (
          <WindowControls />
        )}
        {/*
          Hidden while collapsed.

          Folded away, this bar sits directly above the approval prompt, which
          asks the same question with its own Yes/No. Two sets of controls for
          one decision, stacked, is a worse thing to look at than a strip that
          only says which file is waiting — and the diff is one click away.
        */}

      </header>

      {/*
        Shown even while collapsed. Folded away, the header still carries both
        decisions, so a reviewer can approve from there — and an approval that
        would be held is exactly what this has to say before they press it.
      */}
      {baseChanged.change && (
        <BaseChangedBanner
          change={baseChanged.change}
          refreshing={baseChanged.refreshing}
          onRefresh={() => void baseChanged.refresh()}
        />
      )}

      {/*
        The diff takes the rest of the window and scrolls on its own, so the
        header — the file name and the two decisions — stays put however long
        the change is.
      */}
      {/* Collapsed, the header IS the panel: the file name, what is left to
          review, and both decisions all live there, so folding the diff away
          hides the code without hiding the question. */}
      {!collapsed && (
      <div className="min-h-0 flex-1 overflow-auto">
        <Suspense
          fallback={
            <div className="p-4 text-sm text-text-tertiary">{t('reviewDiff.loading')}</div>
          }
        >
          <ReviewDiffSurface
            /*
             * Remounted when the review is rebuilt against a different base
             * (#359).
             *
             * The renderer owns an edit session that outlives prop changes —
             * deliberately, so typing survives answering a hunk elsewhere. That
             * same persistence meant a refreshed base never reached the screen:
             * measured, React re-rendered with the new content (setPreview and
             * the following render both logged the new length) and the diff on
             * screen did not change at all.
             *
             * Keyed on the base rather than reset from inside, because the
             * session is the renderer's to own; a new base is a new review, and
             * a new review deserves a fresh one. Cheap in practice: this only
             * changes when the file actually moved under an open review.
             *
             * A digest rather than the length: replacing one character leaves
             * the length identical, and "the reviewer edited a line in place"
             * is the ordinary case here, not a corner one.
             */
            key={`${preview.filePath}:${baseKey}`}
            preview={preview}
            proposedContents={edited.contents}
            onEdit={edited.applyEdit}
            isHunkEdited={edited.isHunkEdited}
            onResetHunk={resetHunk}
            // Omitted when there is no split to pick from, which is what keeps
            // the per-hunk controls off that diff entirely.
            decisions={canPickHunks ? decisions : undefined}
          />
        </Suspense>
      </div>
      )}
        <footer className={`workbench-diff-actions flex shrink-0 items-center gap-2 ${collapsed ? 'hidden' : ''}`}>
          {/*
            A count of what is still open, not a control.

            Answering a hunk collapses it out of the diff, so the screen already
            says which ones are left; this only puts a number on it for a long
            file where the remaining ones are off-screen.
          */}
          {canPickHunks && (
            <>
              {/* Before the checkbox, so the checkbox keeps its place as the
                  count appears and disappears. */}
              {decisions.openCount > 0 && (
                <span className="text-xs text-text-tertiary">
                  {t('diffPage.hunk.remaining', { count: decisions.openCount })}
                </span>
              )}
              <SelectAllHunks decisions={decisions} disabled={resolving} />
              <span className="mx-1 h-4 w-px bg-border-default" aria-hidden />
            </>
          )}
          {/*
            The way out of answering every single edit (#393).

            Plain, not coloured like the two decisions beside it: it is an offer
            rather than the answer this screen is asking for. Disabled on the
            same condition as Confirm, because it answers this request the same
            way and additionally installs the session rule — offering it while
            nothing is ticked would read as "allow everything" and send a
            refusal.
          */}
          <button
            type="button"
            className="rounded border border-border-default px-3 py-1.5 text-sm text-text-secondary hover:bg-surface-hover disabled:opacity-50"
            disabled={resolving || (canPickHunks && decisions.keptCount === 0)}
            onClick={() => void resolve(true, true)}
          >
            {t('diffPage.allowAllEdits')}
          </button>
          <span className="mx-1 h-4 w-px bg-border-default" aria-hidden />
          <button
            type="button"
            className="rounded bg-state-success-bg px-3 py-1.5 text-sm text-state-success-fg disabled:opacity-50"
            // Nothing ticked is a refusal, and this button does not say that.
            // Confirming here would answer no while reading "confirm".
            disabled={resolving || (canPickHunks && decisions.keptCount === 0)}
            onClick={() => void resolve(true)}
          >
            {t('diffPage.confirm')}
          </button>
          <button
            type="button"
            className="rounded bg-state-error-bg px-3 py-1.5 text-sm text-state-error-fg disabled:opacity-50"
            disabled={resolving}
            onClick={() => void resolve(false)}
          >
            {t('diffPage.cancel')}
          </button>
        </footer>
    </div>
  );
}

/**
 * What the window is called, before the file name is known.
 *
 * Not translated, and deliberately: this is the tab label, which sits next to
 * source file names in an editor's tab strip. "Diff" reads the same to every
 * developer, and a localized word here would be the odd one out in that row.
 *
 * This is NOT licence to leave other strings in English. It holds because the
 * row this word sits in is filenames; anything inside the page sits beside
 * translated text and has to match it. The hunk buttons were left half-English
 * on exactly this reasoning once, and read as a bug.
 */
const DIFF_TITLE_PREFIX = 'Diff';

/**
 * The label before the file name arrives, and for a request with no file to
 * name. Spelled out rather than a bare "Diff" so a tab in this state reads as a
 * screen rather than a truncated title.
 */
const DIFF_TITLE_FALLBACK = 'Diff view';

/**
 * What this page should call the tab it is drawn in — or '' to leave the tab's
 * name alone.
 *
 * An overlay names nothing. It is drawn OVER a chat that still owns the tab, and
 * the IDE takes an editor tab's label from document.title and persists it: a
 * review shown as an overlay would rename the chat underneath, and the wrong
 * name would outlive the overlay. Settings hit exactly this and answers it the
 * same way (see settingsTabTitle).
 *
 * Exported so the rule can be asserted directly, without a window to inspect.
 */
export function diffTabTitle(fileName: string, isOverlay: boolean): string {
  if (isOverlay) return '';
  return fileName ? `${DIFF_TITLE_PREFIX}: ${fileName}` : DIFF_TITLE_FALLBACK;
}
