import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ChevronDownIcon,
  ChevronRightIcon,
  DocumentIcon,
  FolderIcon,
} from '@heroicons/react/24/outline';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { MessageType } from '@/shared';
import { useTranslation } from '@/i18n';
import { insertIntoComposer } from '../ChatInput/composerEvents';
import { PanelChrome } from './PanelChrome';
import { FileViewer } from './FileViewer';
import { ProjectSearch } from './ProjectSearch';
import { FileContextMenu, type FileMenuAction, type FileMenuState } from './FileContextMenu';
import { absolutePath, type DirEntry } from './panelFiles';
import { readPanelHeight, setPanelOpen, usePanelOpen } from './panelState';

interface ListAnswer {
  status?: string;
  error?: string;
  entries?: DirEntry[];
  truncated?: boolean;
}

interface Row {
  entry: DirEntry;
  depth: number;
}

/**
 * The project file panel: a `.gitignore`-aware tree that loads a folder when it is
 * opened, and one read-only viewer beside it. "Open file" and "Reveal" still go to
 * the operating system's own editor, exactly like every other file link in the app.
 */
export function FilesPanel() {
  const dir = useWorkingDirOrNull();
  return <ProjectFiles key={JSON.stringify([dir?.workingDirectory, dir?.workspaceId])} />;
}

function ProjectFiles() {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  const open = usePanelOpen('files');
  const [height, setHeight] = useState(() => readPanelHeight('files'));
  const [entries, setEntries] = useState<Record<string, DirEntry[]>>({});
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [focusPath, setFocusPath] = useState<string | null>(null);
  const [viewing, setViewing] = useState<string | null>(null);
  const [reveal, setReveal] = useState<{ line: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [menu, setMenu] = useState<FileMenuState | null>(null);
  const tree = useRef<HTMLDivElement>(null);

  const load = useCallback(
    async (path: string) => {
      if (!workingDir) return;
      try {
        const answer = await send<ListAnswer>(MessageType.LIST_PROJECT_DIRECTORY, {
          workingDir,
          path,
        });
        if (answer?.status !== 'ok') throw new Error(answer?.error || t('files.listFailed'));
        setEntries((current) => ({ ...current, [path]: answer.entries ?? [] }));
      } catch (caught) {
        setError(caught instanceof Error ? caught.message : t('files.listFailed'));
      }
    },
    [send, t, workingDir],
  );

  // The root is read when the panel is opened for a project; switching project starts over.
  useEffect(() => {
    if (!open || !workingDir) return;
    // Refresh the listing without losing the expanded tree, viewer or scroll position.
    setError(null);
    void load('');
  }, [open, workingDir, load]);

  // The flattened visible tree: only expanded folders, with their depth. Memoized so
  // the keyboard and click callbacks below are not rebuilt on every render.
  const rows = useMemo(() => {
    const collected: Row[] = [];
    const walk = (path: string, depth: number) => {
      for (const entry of entries[path] ?? []) {
        collected.push({ entry, depth });
        if (entry.isDirectory && expanded.has(entry.path)) walk(entry.path, depth + 1);
      }
    };
    walk('', 0);
    return collected;
  }, [entries, expanded]);

  const focusRow = useCallback((path: string) => {
    setFocusPath(path);
    requestAnimationFrame(() => {
      const element = Array.from(tree.current?.querySelectorAll<HTMLElement>('[data-row-path]') ?? [])
        .find((row) => row.dataset.rowPath === path);
      element?.focus();
    });
  }, []);

  const toggle = useCallback(
    (entry: DirEntry) => {
      if (!entry.isDirectory) {
        setViewing(entry.path);
        setReveal(null);
        return;
      }
      setExpanded((current) => {
        const next = new Set(current);
        if (next.has(entry.path)) next.delete(entry.path);
        else {
          next.add(entry.path);
          if (!entries[entry.path]) void load(entry.path);
        }
        return next;
      });
    },
    [entries, load],
  );

  const onKeyDown = useCallback(
    (event: React.KeyboardEvent<HTMLDivElement>) => {
      if (rows.length === 0) return;
      const index = rows.findIndex((row) => row.entry.path === focusPath);
      const current = index >= 0 ? rows[index] : undefined;
      const moveTo = (next: number) => {
        const row = rows[Math.max(0, Math.min(rows.length - 1, next))];
        if (row) focusRow(row.entry.path);
      };
      switch (event.key) {
        case 'ArrowDown':
          event.preventDefault();
          moveTo(index < 0 ? 0 : index + 1);
          break;
        case 'ArrowUp':
          event.preventDefault();
          moveTo(index < 0 ? rows.length - 1 : index - 1);
          break;
        case 'Home':
          event.preventDefault();
          moveTo(0);
          break;
        case 'End':
          event.preventDefault();
          moveTo(rows.length - 1);
          break;
        case 'ArrowRight':
          event.preventDefault();
          if (!current) return;
          if (current.entry.isDirectory && !expanded.has(current.entry.path)) toggle(current.entry);
          else moveTo(index + 1);
          break;
        case 'ArrowLeft':
          event.preventDefault();
          if (!current) return;
          if (current.entry.isDirectory && expanded.has(current.entry.path)) toggle(current.entry);
          else {
            const parent = rows
              .slice(0, Math.max(index, 0))
              .reverse()
              .find((row) => row.depth < current.depth);
            if (parent) focusRow(parent.entry.path);
          }
          break;
        case 'Enter':
          event.preventDefault();
          if (current) toggle(current.entry);
          break;
        default:
          break;
      }
    },
    [expanded, focusPath, focusRow, rows, toggle],
  );

  // The context menu closes on any click or Escape; that lives with the menu.

  const run = useCallback(
    (entry: DirEntry, action: FileMenuAction) => {
      setMenu(null);
      if (!workingDir) return;
      switch (action) {
        case 'view':
          setViewing(entry.path);
          setReveal(null);
          break;
        case 'open':
          void send(MessageType.OPEN_FILE, {
            filePath: absolutePath(workingDir, entry.path),
            workingDir,
          }).catch(() => undefined);
          break;
        case 'reveal':
          void send(MessageType.REVEAL_PATH, {
            path: absolutePath(workingDir, entry.path),
            workingDir,
          }).catch(() => undefined);
          break;
        case 'copy':
          void navigator.clipboard?.writeText(entry.path).catch(() => undefined);
          break;
        case 'mention':
          insertIntoComposer(`@${entry.path} `);
          break;
      }
    },
    [send, workingDir],
  );

  const closePanel = useCallback(() => setPanelOpen('files', false), []);

  return (
    <div className={open ? 'contents' : 'hidden'}>
      <PanelChrome
        id="files"
        title={t('files.title')}
        height={height}
        onHeight={setHeight}
        onClose={closePanel}
      >
        <div data-alone={viewing ? undefined : ''} className="files-panel-tree flex shrink-0 flex-col border-border-subtle">
          <ProjectSearch
            workingDir={workingDir}
            onOpen={(path, line) => {
              setViewing(path);
              setReveal({ line });
            }}
          >
          <div
            ref={tree}
            role="tree"
            aria-label={t('files.tree')}
            onKeyDown={onKeyDown}
            className="workbench-panel-scroll min-h-0 flex-1 overflow-auto py-1"
          >
            {error && (
              <p role="alert" className="px-2 py-1 text-caption text-state-error-fg">
                {error}
              </p>
            )}
            {!error && rows.length === 0 && (
              <p className="px-2 py-1 text-caption text-text-secondary">{t('files.empty')}</p>
            )}
            {rows.map(({ entry, depth }) => {
              const isOpen = entry.isDirectory && expanded.has(entry.path);
              return (
                <button
                  key={entry.path}
                  type="button"
                  role="treeitem"
                  aria-level={depth + 1}
                  aria-expanded={entry.isDirectory ? isOpen : undefined}
                  aria-selected={viewing === entry.path}
                  data-row-path={entry.path}
                  tabIndex={focusPath === entry.path ? 0 : -1}
                  onClick={() => {
                    setFocusPath(entry.path);
                    if (entry.isDirectory) toggle(entry);
                    else {
                      setViewing(entry.path);
                      setReveal(null);
                    }
                  }}
                  onDoubleClick={() => entry.isDirectory && toggle(entry)}
                  onFocus={() => setFocusPath(entry.path)}
                  onContextMenu={(event) => {
                    event.preventDefault();
                    setFocusPath(entry.path);
                    setMenu({ x: event.clientX, y: event.clientY, entry });
                  }}
                  className={`flex w-full items-center gap-1 rounded-sm pe-2 py-0.5 text-start text-caption hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus ${
                    viewing === entry.path ? 'bg-surface-hover text-text-primary' : 'text-text-secondary'
                  }`}
                  style={{ paddingInlineStart: `${depth * 12 + 8}px` }}
                  title={entry.path}
                >
                  {entry.isDirectory ? (
                    isOpen ? <ChevronDownIcon className="h-3.5 w-3.5 shrink-0" aria-hidden /> : <ChevronRightIcon className="h-3.5 w-3.5 shrink-0" aria-hidden />
                  ) : (
                    <span className="h-3.5 w-3.5 shrink-0" aria-hidden />
                  )}
                  {entry.isDirectory ? (
                    <FolderIcon className="h-4 w-4 shrink-0 text-text-tertiary" aria-hidden />
                  ) : (
                    <DocumentIcon className="h-4 w-4 shrink-0 text-text-tertiary" aria-hidden />
                  )}
                  <span className="truncate" dir="ltr">{entry.name}</span>
                </button>
              );
            })}
          </div>
          </ProjectSearch>
        </div>
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          {viewing && workingDir ? (
            <FileViewer workingDir={workingDir} path={viewing} reveal={reveal} onClose={() => setViewing(null)} />
          ) : (
            <p className="p-3 text-label text-text-secondary">{t('files.noFile')}</p>
          )}
        </div>
      </PanelChrome>
      {menu && <FileContextMenu menu={menu} onRun={run} onClose={() => setMenu(null)} />}
    </div>
  );
}
