import { useState, useCallback, useEffect, useRef, useMemo, type RefObject } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, workingDirName } from '@/shared';
import { useProjectsList } from '@/hooks/useProjectsList';
import {
  MENTION_LIMIT_PER_PROJECT,
  MENTION_LIMIT_UNLINKED,
  UNLINKED_MIN_QUERY,
  mentionGroupsOf,
  mentionPath,
  pickUnlinkedCandidates,
  type MentionGroup,
} from '@/workspaces/mentionGroups';
import { buildProjects } from '@/workspaces/projectTags';
import type { WorkspaceProject } from '@/workspaces/types';
import { findMentionAtCaret, formatMention, mentionNeedsQuotes } from '@/utils/mentionToken';
import { replaceRangeWithText } from '../RichInput/replaceRangeWithText';
import { reportFileSuggestion } from '../fileSuggestionTrust';

export enum MentionItemType {
  File = 'file',
  Directory = 'directory',
}

export class MentionResult {
  readonly relativePath: string;
  readonly type: MentionItemType;
  /**
   * 0-based indices (ascending) into {@link relativePath} of the characters the
   * backend's fuzzy search matched against the query. Forwarded verbatim from
   * the backend response — never edited or recomputed here (raw data
   * preservation principle). Undefined when the backend omits it (e.g. empty
   * query).
   */
  readonly matchIndices?: number[];
  /**
   * The project the file belongs to. Set only when the menu shows several
   * projects (a workspace, or projects offered for linking); a menu over one
   * project leaves it unset and behaves as it always has.
   */
  readonly project?: WorkspaceProject;
  /** The project is not linked to the chat: choosing this row links it first. */
  readonly requiresLink: boolean;

  constructor(params: {
    relativePath: string;
    type: MentionItemType;
    matchIndices?: number[];
    project?: WorkspaceProject;
    requiresLink?: boolean;
  }) {
    this.relativePath = params.relativePath;
    this.type = params.type;
    this.matchIndices = params.matchIndices;
    this.project = params.project;
    this.requiresLink = params.requiresLink ?? false;
  }

  get displayName(): string {
    const segments = this.relativePath.replace(/\/$/, '').split('/');
    return segments[segments.length - 1] ?? this.relativePath;
  }

  /** The same file, tagged with the project it came from. */
  withProject(project: WorkspaceProject, requiresLink = false): MentionResult {
    return new MentionResult({
      relativePath: this.relativePath,
      type: this.type,
      matchIndices: this.matchIndices,
      project,
      requiresLink,
    });
  }
}

interface ListProjectFilesPayload {
  requestId: string;
  files: Array<{ relativePath: string; type: string; matchIndices?: number[] }>;
  /** The project's own `fileSuggestion` command, which did not run because it is not trusted. */
  untrustedFileSuggestion?: { command: string; sha256: string };
}

interface MentionState {
  isActive: boolean;
  /** What is searched for: what the user typed after the `@`, without a quote they opened. */
  query: string;
  /** The user typed `@"`: a quote stands between the `@` and the query, and spaces belong to it. */
  quoted: boolean;
  triggerIndex: number;
  results: MentionResult[];
  selectedIndex: number;
  isLoading: boolean;
}

/** The outcome of linking a project to the chat, as the composer reports it. */
export type LinkOutcome = { ok: true } | { ok: false; error: string };

/**
 * Whether the "save as a workspace" box starts ticked. The board draws it ticked
 * (2F): linking a project is usually the start of working across both, and the
 * choice is one click either way.
 */
export const SAVE_AS_WORKSPACE_DEFAULT = true;

interface UseMentionParams {
  workingDirectory: string | null | undefined;
  /**
   * Called with the inserted path token (no trailing space), the caret offset
   * immediately after the inserted `token + ' '`, and the full composer value
   * that offset applies to, so the composer can highlight the token as a chip,
   * restore the caret, and re-run caret-dependent checks (e.g. reopening the
   * slash command panel) without waiting for a rerender. Fired once per
   * successful {@link UseMentionReturn.selectResult}.
   */
  onInsertMention: (token: string, caretOffset: number, nextValue: string) => void;
  value: string;
  onChange: (value: string) => void;
  /**
   * The composer's editable element. Mention inserts go through the browser's
   * editing pipeline on this node so they land in its undo history (issue
   * #286). Optional so the hook stays usable without a mounted editor; without
   * it the insert falls back to writing the value directly, which works but is
   * not undoable.
   */
  inputRef?: RefObject<HTMLElement | null>;
  /**
   * The projects of the chat's workspace, the main project first. With two or
   * more, `@` searches each and groups the results by project. Absent (or one
   * project) the menu searches the working directory only, as it always has.
   */
  projects?: readonly WorkspaceProject[];
  /**
   * Links a known project to the chat. When given, `@` also offers files of the
   * known projects the chat does not have, and choosing one calls this before the
   * mention is inserted.
   */
  onLinkProject?: (project: WorkspaceProject, options: { saveAsWorkspace: boolean }) => Promise<LinkOutcome>;
}

/** What the menu's footer shows about linking. */
export interface MentionLinkState {
  /** The project the highlighted unlinked row would link. */
  project: WorkspaceProject | null;
  saveAsWorkspace: boolean;
  setSaveAsWorkspace: (value: boolean) => void;
  /** A link is in flight; the rows wait for it. */
  busy: boolean;
  /** Why the last link failed, until the next attempt. */
  error: string | null;
  /** The names of the projects a saved workspace would hold. */
  workspaceNames: string[];
}

/**
 * Build the inline path token for a selected mention result. The token is
 * prefixed with `@` so Claude Code CLI can recognise it as a file reference.
 * Directories get a single trailing slash (added only when not already present).
 * Examples: `@src/App.tsx`, `@src/utils/`. A file of a linked project is written
 * as an absolute path, since a relative one would be read from the main project.
 * A path with whitespace in it is quoted, `@"my docs/a b.md"`, because the CLI ends
 * an unquoted token at the first space (see `formatMention`).
 */
export function buildMentionToken(result: MentionResult): string {
  const path = mentionPath(result.project, result.relativePath);
  if (result.type === MentionItemType.Directory) {
    // An absolute Windows path keeps its own separator at the end too.
    const backslash = String.fromCharCode(92);
    const separator = path.includes(backslash) && !path.includes('/') ? backslash : '/';
    return formatMention(path.endsWith('/') || path.endsWith(backslash) ? path : `${path}${separator}`);
  }
  return formatMention(path);
}

interface UseMentionReturn {
  isActive: boolean;
  results: MentionResult[];
  selectedIndex: number;
  isLoading: boolean;
  /** Where the results change project, for the group headers; empty when the menu is not grouped. */
  groups: MentionGroup[];
  /** The footer's linking state; null while no row of an unlinked project is listed. */
  link: MentionLinkState | null;
  detectMention: (value: string, cursorPosition: number) => void;
  handleKeyDown: (e: React.KeyboardEvent<HTMLElement>) => boolean;
  highlightResult: (index: number) => void;
  selectResult: (index: number) => void;
  close: () => void;
}

const DEBOUNCE_MS = 150;
/** Projects not linked to the chat are searched later than the chat's own: they are the secondary answer. */
const UNLINKED_DEBOUNCE_MS = 350;

function toResults(files: ListProjectFilesPayload['files'] | undefined, project?: WorkspaceProject, requiresLink = false): MentionResult[] {
  return (files ?? []).map(
    f =>
      new MentionResult({
        relativePath: f.relativePath,
        type: f.type === 'directory' ? MentionItemType.Directory : MentionItemType.File,
        matchIndices: f.matchIndices,
        project,
        requiresLink,
      }),
  );
}

export function useMention(params: UseMentionParams): UseMentionReturn {
  const { workingDirectory, onInsertMention, value, onChange, inputRef, projects, onLinkProject } = params;
  const bridge = useBridgeContext();
  // The searches below are called from timers and effects; reading the bridge and the
  // directory through refs keeps them one function for the life of the hook.
  const bridgeRef = useRef(bridge);
  bridgeRef.current = bridge;
  const workingDirectoryRef = useRef(workingDirectory);
  workingDirectoryRef.current = workingDirectory;

  const [state, setState] = useState<MentionState>({
    isActive: false,
    query: '',
    quoted: false,
    triggerIndex: -1,
    results: [],
    selectedIndex: 0,
    isLoading: false,
  });
  const stateRef = useRef(state);
  stateRef.current = state;

  const debounceTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const unlinkedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const valueRef = useRef(value);
  valueRef.current = value;

  // The chat's own results and the unlinked projects' are fetched separately and
  // merged into `state.results`; a late answer to an older query must not replace
  // a newer one.
  const chatResultsRef = useRef<MentionResult[]>([]);
  const unlinkedResultsRef = useRef<MentionResult[]>([]);
  const chatSeqRef = useRef(0);
  const unlinkedSeqRef = useRef(0);

  // The chat's projects: its workspace's, or the one directory it runs in.
  const chatProjects = useMemo(
    () => (projects && projects.length > 0 ? projects : workingDirectory ? buildProjects([workingDirectory]) : []),
    [projects, workingDirectory],
  );
  const chatProjectsRef = useRef(chatProjects);
  chatProjectsRef.current = chatProjects;
  const canLink = onLinkProject !== undefined;
  const onLinkProjectRef = useRef(onLinkProject);
  onLinkProjectRef.current = onLinkProject;

  // The known projects are asked for the first time `@` is used with linking on.
  const [projectsWanted, setProjectsWanted] = useState(false);
  const known = useProjectsList(canLink && projectsWanted);
  const knownRef = useRef(known);
  knownRef.current = known;

  const [saveAsWorkspace, setSaveAsWorkspace] = useState(SAVE_AS_WORKSPACE_DEFAULT);
  const [linking, setLinking] = useState(false);
  const [linkError, setLinkError] = useState<string | null>(null);

  /** Merge the two result lists into what the menu shows, tagging the chat's own results when the menu is grouped. */
  const publish = useCallback((resetSelection: boolean) => {
    // Secondary matches may resolve first. Keep them buffered until the local rows are ready.
    if (!resetSelection && debounceTimerRef.current !== null) return;
    const own = chatProjectsRef.current;
    const chat = chatResultsRef.current;
    const unlinked = unlinkedResultsRef.current;
    // Reserve the project header before slower secondary searches can add groups.
    const grouped = own.length > 1 || !!onLinkProjectRef.current;
    const tagged = grouped && own.length === 1 ? chat.map(result => (result.project ? result : result.withProject(own[0]))) : chat;
    setState(prev => !resetSelection && prev.isLoading ? prev : ({
      ...prev,
      results: [...tagged, ...unlinked],
      selectedIndex: resetSelection ? 0 : prev.selectedIndex,
      isLoading: false,
    }));
  }, []);

  const clearTimers = useCallback(() => {
    if (debounceTimerRef.current !== null) {
      clearTimeout(debounceTimerRef.current);
      debounceTimerRef.current = null;
    }
    if (unlinkedTimerRef.current !== null) {
      clearTimeout(unlinkedTimerRef.current);
      unlinkedTimerRef.current = null;
    }
  }, []);

  const close = useCallback(() => {
    clearTimers();
    chatSeqRef.current += 1;
    unlinkedSeqRef.current += 1;
    chatResultsRef.current = [];
    unlinkedResultsRef.current = [];
    setLinkError(null);
    setState({
      isActive: false,
      query: '',
      quoted: false,
      triggerIndex: -1,
      results: [],
      selectedIndex: 0,
      isLoading: false,
    });
  }, [clearTimers]);

  const search = useCallback(
    (query: string) => {
      const workingDirectory = workingDirectoryRef.current;
      if (!workingDirectory) return;

      setState(prev => ({ ...prev, isLoading: true }));
      const seq = ++chatSeqRef.current;
      const own = chatProjectsRef.current;
      const bridge = bridgeRef.current;

      if (own.length < 2) {
        bridge
          .send<ListProjectFilesPayload>(MessageType.LIST_PROJECT_FILES, {
            query,
            workingDir: workingDirectory,
            limit: 20,
          })
          .then((payload: ListProjectFilesPayload) => {
            reportFileSuggestion(workingDirectory, payload?.untrustedFileSuggestion);
            if (seq !== chatSeqRef.current) return;
            chatResultsRef.current = toResults(payload?.files);
            publish(true);
          })
          .catch(() => {
            if (seq !== chatSeqRef.current) return;
            chatResultsRef.current = [];
            publish(true);
          });
        return;
      }

      // A workspace: one search per project, merged in the projects' order and
      // each result tagged with the project it came from.
      void Promise.all(
        own.map(project =>
          bridge
            .send<ListProjectFilesPayload>(MessageType.LIST_PROJECT_FILES, {
              query,
              workingDir: project.path,
              limit: MENTION_LIMIT_PER_PROJECT,
            })
            .then(payload => {
              reportFileSuggestion(project.path, payload?.untrustedFileSuggestion);
              return toResults(payload?.files, project);
            })
            .catch(() => [] as MentionResult[]),
        ),
      ).then(lists => {
        if (seq !== chatSeqRef.current) return;
        chatResultsRef.current = lists.flat();
        publish(true);
      });
    },
    [publish],
  );

  /** The known projects the chat does not have, searched for files; needs a query long enough to mean something. */
  const searchUnlinked = useCallback(
    (query: string) => {
      const seq = ++unlinkedSeqRef.current;
      if (!onLinkProjectRef.current || query.trim().length < UNLINKED_MIN_QUERY) {
        if (unlinkedResultsRef.current.length > 0) {
          unlinkedResultsRef.current = [];
          publish(false);
        }
        return;
      }
      const own = chatProjectsRef.current;
      const workingDirectory = workingDirectoryRef.current;
      const ownPaths = own.length > 0 ? own.map(project => project.path) : workingDirectory ? [workingDirectory] : [];
      const candidates = pickUnlinkedCandidates(knownRef.current.projects, knownRef.current.favoritePaths, ownPaths);
      if (candidates.length === 0) return;

      // Linking appends the project to the chat's list, so it will sit at the position that is the
      // list's length now (the main project is at 0): that is its colour once linked, and it is
      // the same for every candidate, since only one of them is linked at a time. A chat in one
      // project has a list of one, so a candidate is the second.
      const colorIndex = Math.max(own.length, ownPaths.length);
      void Promise.all(
        candidates.map((candidate) => {
          const project: WorkspaceProject = {
            path: candidate.path,
            name: candidate.name || workingDirName(candidate.path),
            isMain: false,
            colorIndex,
          };
          return bridgeRef.current
            .send<ListProjectFilesPayload>(MessageType.LIST_PROJECT_FILES, {
              query,
              workingDir: candidate.path,
              limit: MENTION_LIMIT_UNLINKED,
              // Not this chat's project: the core searches its built-in index only and never runs
              // the user's `fileSuggestion` command there.
              unlinked: true,
            })
            .then(payload => toResults(payload?.files, project, true))
            .catch(() => [] as MentionResult[]);
        }),
      ).then(lists => {
        if (seq !== unlinkedSeqRef.current || !stateRef.current.isActive) return;
        unlinkedResultsRef.current = lists.flat();
        publish(false);
      });
    },
    [publish],
  );

  // The project list may arrive after the query was typed; ask again once it is here.
  const knownProjects = known.projects;
  useEffect(() => {
    if (!canLink || !stateRef.current.isActive) return;
    searchUnlinked(stateRef.current.query);
  }, [canLink, knownProjects, searchUnlinked]);

  const detectMention = useCallback(
    (newValue: string, cursorPosition: number) => {
      // The `@` span the caret is in: `@query`, or `@"query` once the user opened a quote so the
      // query can hold spaces. An email's `@`, and a mention the caret has moved past, are none.
      const mention = findMentionAtCaret(newValue, cursorPosition);
      if (!mention) {
        if (state.isActive) close();
        return;
      }
      const { start: lastAtIndex, query: queryText, quoted } = mention;

      const isAlreadyActive = state.isActive && state.triggerIndex === lastAtIndex;

      setState(prev => ({
        ...prev,
        isActive: true,
        query: queryText,
        quoted,
        triggerIndex: lastAtIndex,
        selectedIndex: isAlreadyActive ? prev.selectedIndex : 0,
      }));
      if (canLink) setProjectsWanted(true);
      if (!isAlreadyActive) setLinkError(null);

      // Debounced search
      if (debounceTimerRef.current !== null) {
        clearTimeout(debounceTimerRef.current);
      }
      debounceTimerRef.current = setTimeout(() => {
        debounceTimerRef.current = null;
        search(queryText);
      }, DEBOUNCE_MS);

      if (canLink) {
        if (unlinkedTimerRef.current !== null) clearTimeout(unlinkedTimerRef.current);
        unlinkedTimerRef.current = setTimeout(() => {
          unlinkedTimerRef.current = null;
          searchUnlinked(queryText);
        }, UNLINKED_DEBOUNCE_MS);
      }
    },
    [state.isActive, state.triggerIndex, close, search, searchUnlinked, canLink],
  );

  /** Put the result's token where the `@query` span is and report it. */
  const insertResult = useCallback(
    (result: MentionResult) => {
      const { triggerIndex, query, quoted } = stateRef.current;
      if (triggerIndex === -1) {
        close();
        return;
      }

      // Replace the `@query` span (from the `@` through the typed query, an opening quote
      // included) with the resolved path token plus a trailing space, keeping surrounding text intact.
      const token = buildMentionToken(result);
      const currentValue = valueRef.current;
      const spanEnd = triggerIndex + 1 + (quoted ? 1 : 0) + query.length;
      const before = currentValue.slice(0, triggerIndex);
      const after = currentValue.slice(spanEnd);
      const newValue = before + token + ' ' + after;
      const caretOffset = triggerIndex + token.length + 1;

      // Hand the edit to the browser so it lands in the undo history (issue
      // #286); only report the value ourselves when it declines, since a
      // browser-performed edit fires `input` and the composer syncs from that.
      const el = inputRef?.current ?? null;
      const handledByBrowser = el
        ? replaceRangeWithText(el, triggerIndex, spanEnd, token + ' ')
        : false;
      if (!handledByBrowser) onChange(newValue);

      onInsertMention(token, caretOffset, newValue);

      close();
    },
    [onInsertMention, onChange, close, inputRef],
  );

  const selectResult = useCallback(
    (index: number) => {
      const result = state.results[index];
      if (!result || !workingDirectory) return;

      if (!result.requiresLink || !result.project) {
        insertResult(result);
        return;
      }

      // A project the chat does not have: link it, then insert. The row waits for
      // the answer; a failure leaves the menu open with the reason.
      const link = onLinkProjectRef.current;
      if (!link || linking) return;
      const mentionAt = state.triggerIndex;
      setLinking(true);
      setLinkError(null);
      void link(result.project, { saveAsWorkspace })
        .then(outcome => {
          if (!outcome.ok) {
            setLinkError(outcome.error);
            return;
          }
          // The user may have moved on while the link was made; the project stays
          // linked either way, but the token only goes where the mention still is.
          if (stateRef.current.isActive && stateRef.current.triggerIndex === mentionAt) insertResult(result);
          else close();
        })
        .finally(() => setLinking(false));
    },
    [state.results, state.triggerIndex, workingDirectory, insertResult, close, linking, saveAsWorkspace],
  );

  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent<HTMLElement>): boolean => {
      if (!state.isActive) return false;

      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setState(prev => ({
          ...prev,
          selectedIndex: prev.results.length > 0 ? (prev.selectedIndex + 1) % prev.results.length : 0,
        }));
        return true;
      }

      if (e.key === 'ArrowUp') {
        e.preventDefault();
        setState(prev => ({
          ...prev,
          selectedIndex:
            prev.results.length > 0
              ? (prev.selectedIndex - 1 + prev.results.length) % prev.results.length
              : 0,
        }));
        return true;
      }

      if (e.key === 'Tab') {
        if (state.results.length > 0) {
          e.preventDefault();
          const result = state.results[state.selectedIndex];
          // Completing a path only means something inside the main project; a file
          // of another project is chosen, not completed.
          if (result && result.project && !result.project.isMain) {
            selectResult(state.selectedIndex);
            return true;
          }
          if (result) {
            const completedPath = result.relativePath + (result.type === MentionItemType.Directory ? '/' : '');
            const currentValue = valueRef.current;
            // A path with a space in it can only go on inside a quote: open one when the user has not.
            const opensQuote = !state.quoted && mentionNeedsQuotes(completedPath);
            const queryStart = state.triggerIndex + 1;
            const queryEnd = queryStart + (state.quoted ? 1 : 0) + state.query.length;
            const replaceFrom = state.quoted ? queryStart + 1 : queryStart;
            const completion = opensQuote ? `"${completedPath}` : completedPath;
            const before = currentValue.slice(0, replaceFrom);
            const after = currentValue.slice(queryEnd);
            const newValue = before + completion + after;
            // Same reasoning as selectResult: let the browser make the edit so
            // Tab-completion stays undoable (issue #286).
            const el = inputRef?.current ?? null;
            const handledByBrowser = el
              ? replaceRangeWithText(el, replaceFrom, queryEnd, completion)
              : false;
            if (!handledByBrowser) onChange(newValue);
            setState(prev => ({
              ...prev,
              query: completedPath,
              quoted: prev.quoted || opensQuote,
            }));
            if (debounceTimerRef.current !== null) {
              clearTimeout(debounceTimerRef.current);
            }
            debounceTimerRef.current = setTimeout(() => {
              debounceTimerRef.current = null;
              search(completedPath);
            }, DEBOUNCE_MS);
          }
          return true;
        }
        return false;
      }

      if (e.key === 'Enter') {
        if (state.results.length > 0) {
          e.preventDefault();
          selectResult(state.selectedIndex);
          return true;
        }
        return false;
      }

      if (e.key === 'Escape') {
        e.preventDefault();
        close();
        return true;
      }

      // Alt+S ticks "save as a workspace" without leaving the composer (Tab is the menu's).
      if (e.altKey && !e.ctrlKey && !e.metaKey && e.code === 'KeyS' && state.results.some(result => result.requiresLink)) {
        e.preventDefault();
        setSaveAsWorkspace(value => !value);
        return true;
      }

      return false;
    },
    [state, selectResult, close, onChange, search, inputRef],
  );

  const groups = useMemo(
    () => (state.results.some(result => result.project) ? mentionGroupsOf(state.results) : []),
    [state.results],
  );

  const link = useMemo<MentionLinkState | null>(() => {
    if (!canLink) return null;
    const selected = state.results[state.selectedIndex];
    if (!selected?.requiresLink) return null;
    const project = selected.project ?? null;
    return {
      project,
      saveAsWorkspace,
      setSaveAsWorkspace,
      busy: linking,
      error: linkError,
      workspaceNames: [...chatProjects.map(own => own.name), ...(project ? [project.name] : [])].filter(
        (name, at, all) => all.indexOf(name) === at,
      ),
    };
  }, [canLink, state.results, state.selectedIndex, saveAsWorkspace, linking, linkError, chatProjects]);

  return {
    isActive: state.isActive,
    results: state.results,
    selectedIndex: state.selectedIndex,
    isLoading: state.isLoading,
    groups,
    link,
    detectMention,
    handleKeyDown,
    highlightResult: index => setState(prev => ({ ...prev, selectedIndex: index })),
    selectResult,
    close,
  };
}
