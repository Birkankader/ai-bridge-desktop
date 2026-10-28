import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useWorkingDir } from '@/contexts/WorkingDirContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import { SessionState } from '@/types';
import { classifyWorkingDirs, WorkingDirEntry } from './classifyWorkingDirs';
import { WorkingDirToggle } from './WorkingDirToggle';
import { WorkingDirMenu } from './WorkingDirMenu';
import { MessageType } from '@/shared';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { useTranslation } from '@/i18n';
import { isMobile } from '@/config/environment';
import { useSettings } from '@/contexts/SettingsContext';
import { WorkspacePickerSection } from '@/components/Workspaces/WorkspacePickerSection';
import type { ChatWorkspace } from '@/workspaces/types';
import { SettingKey } from '@/types/settings';

interface WorkingDirDropdownProps {
  /** `rail` is the project switcher at the head of the session rail. */
  variant?: 'icon' | 'rail';
  /** Rail variant: the project's name as the rail shows it (an alias, if one is set). */
  label?: string;
  /** Rail variant: the line under the name. */
  hint?: string;
  /** Rail variant: the workspace this window works in; the switcher shows it in place of the project. */
  workspace?: ChatWorkspace | null;
}

export function WorkingDirDropdown({ variant = 'icon', label, hint, workspace }: WorkingDirDropdownProps = {}) {
  const { t } = useTranslation('chat');
  const { isConnected, send, subscribe } = useBridgeContext();
  const { workingDirectory, rootDir, workspaceId } = useWorkingDir();
  const { settings, updateSettingWithScope } = useSettings();
  const includeNested = settings[SettingKey.INCLUDE_NESTED_SESSIONS] ?? false;
  const { sessionState } = useSessionContext();
  const navigate = useNavigate();

  const [isOpen, setIsOpen] = useState(false);
  // The picker's search field; a fresh menu starts with it empty.
  const [query, setQuery] = useState('');
  useEffect(() => {
    if (!isOpen) setQuery('');
  }, [isOpen]);
  const [entries, setEntries] = useState<WorkingDirEntry[]>([]);
  const [isLoading, setIsLoading] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);

  const isSessionActive = sessionState === SessionState.Streaming;

  useEffect(() => {
    if (!isOpen) return;
    const handleClickOutside = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setIsOpen(false);
      }
    };
    document.addEventListener('mousedown', handleClickOutside);
    return () => document.removeEventListener('mousedown', handleClickOutside);
  }, [isOpen]);

  // Single fetch path, shared by the automatic load and the refresh button —
  // the button presses exactly what opening the menu already does, so the two
  // can never drift into fetching different things.
  const fetchProjects = useCallback(() => {
    if (!isConnected) return () => {};
    let cancelled = false;
    setIsLoading(true);
    const unsubscribe = subscribe(MessageType.PROJECTS_LIST, (message) => {
      if (cancelled) return;
      const list = (message.payload?.projects as WorkingDirEntry[]) ?? [];
      setEntries(list);
      setIsLoading(false);
      unsubscribe();
    });
    send(MessageType.GET_PROJECTS, {}).catch((error) => {
      // No PROJECTS_LIST will follow a request that failed, so stop the spinner
      // here rather than leaving it up until the menu is closed.
      console.warn('[WorkingDirDropdown] GET_PROJECTS failed', error);
      if (!cancelled) setIsLoading(false);
      unsubscribe();
    });
    return () => {
      cancelled = true;
      unsubscribe();
    };
  }, [isConnected, send, subscribe]);

  // Re-fetch every time the dropdown opens so a session just created in
  // another directory (or descendant tree) shows up without a manual reload.
  useEffect(() => {
    if (!isOpen) return;
    return fetchProjects();
  }, [isOpen, fetchProjects]);

  // The tree is anchored where the user is LOOKING FROM, so opening a session
  // nested under the anchor keeps the same tree with the focus moved onto that
  // entry — rather than re-rooting on the session's own directory, which would
  // look identical to having entered that sub-project directly.
  const classified = useMemo(
    () => classifyWorkingDirs(entries, rootDir),
    [entries, rootDir],
  );

  const onNavigate = useCallback(() => setIsOpen(false), []);

  // Adding a working directory hands off to the host's native folder dialog. The
  // answer comes back on the ACK ({ path }, null when the user cancelled), so we
  // await it with the dialog timeout and route into the new working dir.
  //
  // `setWorkingDirectory` won't help here — its routing guard only fires from
  // PROJECT_SELECTOR (or when leaving with a null dir), and we are sitting on
  // NEW_SESSION. Navigate explicitly the same way our <Link> rows do.
  const onAddWorkingDir = useCallback(async () => {
    try {
      const res = await send<{ path?: string | null }>(MessageType.OPEN_FOLDER_DIALOG, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
      const selectedPath = res?.path;
      if (typeof selectedPath === 'string' && selectedPath.length > 0) {
        // macOS folder dialog appends a trailing slash; strip it so the URL
        // matches sessions-index `projectPath` exactly (no slash).
        const normalized = selectedPath.replace(/\/+$/, '') || selectedPath;
        setIsOpen(false);
        navigate(withWorkingDir(routeToPath(Route.NEW_SESSION), normalized));
      }
    } catch (error) {
      console.error('[WorkingDirDropdown] Folder dialog failed:', error);
    }
  }, [send, navigate]);

  // On mobile the menu anchors to the viewport edges instead of this toggle, so
  // the positioning context has to be dropped — same as SessionDropdown.
  return (
    <div className={`${isMobile() ? '' : 'relative'} ${variant === 'rail' ? 'w-full' : ''}`} ref={containerRef}>
      <WorkingDirToggle
        variant={variant}
        label={label}
        hint={hint}
        workspace={workspace}
        isOpen={isOpen}
        disabled={isSessionActive}
        title={
          isSessionActive
            ? t('sessionHeader.workingDir.switchDisabledTitle')
            : t('sessionHeader.workingDir.switchTitle')
        }
        onClick={() => setIsOpen((prev) => !prev)}
      />

      {isOpen && (
        <WorkingDirMenu
          classified={classified}
          currentPath={rootDir}
          selectedPath={workingDirectory}
          isLoading={isLoading && entries.length === 0}
          isRefreshing={isLoading}
          onRefresh={fetchProjects}
          includeNested={includeNested}
          onToggleIncludeNested={(next) =>
            updateSettingWithScope(SettingKey.INCLUDE_NESTED_SESSIONS, next, 'global')
          }
          onNavigate={onNavigate}
          onAddWorkingDir={onAddWorkingDir}
          workspaceSection={<WorkspacePickerSection onNavigate={onNavigate} query={query} />}
          query={query}
          onQueryChange={setQuery}
          // A workspace window lists its own chats and no nested ones.
          showIncludeNested={!workspaceId}
        />
      )}
    </div>
  );
}
